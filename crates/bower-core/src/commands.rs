//! The first commands of the registry (design section 9.1, D-29).
//!
//! A command holds no state. It changes the app state through `CmdCtx`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bower_config::LineMode;
use bower_config::config::OpenerRule;
use bower_fs::undo::{JournalItem, JournalKind, NewRecord, OldMeta};
use bower_fs::{ElevatedStorage, Glob, SortKey, Storage};
use bower_shared::{BowerError, Entry, ErrorKind, Kind, Location, Scheme};
use nix::unistd::{Gid, Group as UnixGroup, Uid, User};

use crate::FocusId;
use crate::layout::{Axis, Crossing, Pane, Tab};
use crate::notifier::{Notice, NoticeKind};
use crate::opener::{self, OpenAction};
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind, PlanRequest, build_plan};
use crate::preview::{self, PreviewOpen};
use crate::process::{self, ProcessSpec, SpawnMode};
use crate::register::{Clipboard, WaylandClipboard, item_list, system_paste, uri_list};
use crate::sidebar;
use crate::state::{AppState, ChecksumRow, PROPERTIES_CAP, PlaceKind};
use crate::tabs;
use crate::task::{Priority, TaskEngine, TaskId, TaskState, mtime_ns, wire_of};
use crate::undo::{
    ModeChange, OwnerChange, TimesChange, UndoAction, UndoState, redo_last, undo_last,
};
use crate::{CmdCtx, Command, CommandId, Group, InputSpec, Outcome};

/// Show or hide the task list panel (R-30).
///
/// Opening the list closes the palette, because one overlay holds the keyboard
/// at a time (R-88). Closing the list leaves the palette alone, so `Esc` closes
/// only the list.
///
/// The default chord `?` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskList;

impl Command for TaskList {
    fn id(&self) -> CommandId {
        CommandId("task:list")
    }

    fn title(&self) -> &'static str {
        "Task list"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["?"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.tasks_open = !cx.state.tasks_open;
        if cx.state.tasks_open {
            cx.state.palette_open = false;
            cx.state.palette_query.clear();
            cx.state.palette_cursor = 0;
        }
        Outcome::Handled
    }
}

/// Cancel the task under the task cursor (R-30).
///
/// The default chord `d` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskCancel;

impl Command for TaskCancel {
    fn id(&self) -> CommandId {
        CommandId("task:cancel")
    }

    fn title(&self) -> &'static str {
        "Cancel a task"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["d"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let views = cx.tasks.snapshot();
        let Some(view) = views.get(cx.state.task_cursor) else {
            return Outcome::rejected("the task list holds no task at the cursor");
        };
        if view.state != TaskState::Running {
            return Outcome::rejected("the task is not running");
        }
        cx.tasks.cancel(view.id);
        Outcome::Handled
    }
}

/// True when the focused pane shows an archive (R-122, R-132).
pub(crate) fn in_archive(state: &AppState) -> bool {
    state
        .active_tab()
        .and_then(Tab::focused)
        .is_some_and(|pane| matches!(pane.at.scheme, Scheme::Archive { .. }))
}

/// True when the focused pane holds root mode (R-103).
pub(crate) fn root_mode_pane(state: &AppState) -> bool {
    state
        .active_tab()
        .and_then(Tab::focused)
        .is_some_and(|pane| pane.root)
}

/// True when the user storage can read `at` (R-139, D-119).
///
/// The root-only rule uses the user storage, not the elevated storage. A file
/// opens with read access, and a directory returns a readable listing.
pub(crate) fn user_can_read(storage: &dyn Storage, at: &Location) -> bool {
    match storage.stat(at) {
        Ok(entry) => match entry.kind {
            Kind::Dir => storage.read_dir(at).is_ok_and(|listing| listing.readable),
            Kind::File => storage.read_prefix(at, 0).is_ok(),
            _ => true,
        },
        Err(_) => false,
    }
}

/// Reject one write command inside an archive (R-122, D-107).
///
/// The palette hides the row through `Command::archive_ok`, and the run
/// rejects the key of `keymap.toml` too, so an archive changes no file.
fn no_archive(cx: &CmdCtx) -> Option<Outcome> {
    in_archive(cx.state).then(|| Outcome::rejected("not supported inside an archive"))
}

/// The directory that receives the plan items.
///
/// The call gives the directory of the focused pane. When `other` is true, it
/// gives the directory of the pane beside the focused pane, and the tab must
/// hold two panes (R-14).
fn target_dir(state: &AppState, other: bool) -> Option<Location> {
    let tab = state.active_tab()?;
    let focused = state.focused_pane()?;
    if !other {
        return tab.panes.get(&focused).map(|pane| pane.at.clone());
    }
    if tab.panes.len() != 2 {
        return None;
    }
    tab.panes
        .keys()
        .find(|id| **id != focused)
        .and_then(|id| tab.panes.get(id))
        .map(|pane| pane.at.clone())
}

/// The real folder of one pane place (R-138, D-120).
///
/// A pane inside an archive answers the folder of the container file. A shell
/// and a terminal need a real directory.
fn working_dir(at: &Location) -> Location {
    match &at.scheme {
        Scheme::Archive { container } => {
            let folder = container
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("/"));
            Location::from_parts(Scheme::Local, folder)
        }
        _ => at.clone(),
    }
}

/// The conflict policy of one typed answer (R-27, DR-9).
fn conflict_policy_of(answer: &str) -> Option<ConflictPolicy> {
    match answer.trim().to_ascii_lowercase().as_str() {
        "replace" => Some(ConflictPolicy::Replace),
        "keep both" => Some(ConflictPolicy::KeepBoth),
        "skip" => Some(ConflictPolicy::Skip),
        "ask each" => Some(ConflictPolicy::Ask),
        _ => None,
    }
}

/// Build one plan from the item list and the target directory.
///
/// The call asks once for the whole plan when the target holds a name (R-27,
/// DR-9).
fn submit_plan(cx: &mut CmdCtx, kind: PlanKind, other_target: bool) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    // A trash or a delete reads no target name, so it asks no conflict
    // question (R-130). The item itself is the only path.
    if matches!(kind, PlanKind::Trash | PlanKind::Delete) {
        let items = sources
            .into_iter()
            .map(|from| PlanItem {
                to: from.clone(),
                from,
                policy: ConflictPolicy::Replace,
            })
            .collect();
        let plan = Plan {
            kind,
            items,
            total_bytes: None,
        };
        submit_and_drop(cx, plan);
        return Outcome::Handled;
    }
    let Some(target) = target_dir(cx.state, other_target) else {
        return Outcome::rejected("the tab holds no second pane");
    };
    let plan = match paste_plan(cx, kind, &sources, &target, paste_policy(kind)) {
        Ok(plan) => plan,
        Err(outcome) => return outcome,
    };
    submit_and_drop(cx, plan);
    Outcome::Handled
}

/// The conflict policy of one paste or plan kind (R-27, R-110).
///
/// A copy keeps both entries. A move, a trash, and another plan ask the user
/// when the target holds the name.
fn paste_policy(kind: PlanKind) -> ConflictPolicy {
    match kind {
        PlanKind::Copy => ConflictPolicy::KeepBoth,
        _ => ConflictPolicy::Ask,
    }
}

/// The plan of one paste or one other operation on the item list (R-27, R-110).
///
/// A target that holds a name applies the given policy. The `Ask` policy asks
/// once for the whole plan. The call builds the plan again with the answer.
fn paste_plan(
    cx: &mut CmdCtx,
    kind: PlanKind,
    sources: &[Location],
    target: &Location,
    policy: ConflictPolicy,
) -> std::result::Result<Plan, Outcome> {
    let request = PlanRequest {
        kind,
        sources: sources.to_vec(),
        target: target.clone(),
        policy,
        storage: &**cx.storage,
    };
    let plan = build_plan(&request).map_err(|error| Outcome::rejected(error.to_string()))?;
    if !plan
        .items
        .iter()
        .any(|item| item.policy == ConflictPolicy::Ask)
    {
        return Ok(plan);
    }
    let value = cx.ask("The target holds an entry with this name", "replace")?;
    let Some(policy) = conflict_policy_of(&value) else {
        return Err(Outcome::rejected("the answer names no conflict policy"));
    };
    let request = PlanRequest {
        kind,
        sources: sources.to_vec(),
        target: target.clone(),
        policy,
        storage: &**cx.storage,
    };
    build_plan(&request).map_err(|error| Outcome::rejected(error.to_string()))
}

/// Submit one plan and drop the marks of the entries that it removes.
fn submit_and_drop(cx: &mut CmdCtx, plan: Plan) -> TaskId {
    let dropped = match plan.kind {
        PlanKind::Trash | PlanKind::Delete => plan
            .items
            .iter()
            .map(|item| item.from.clone())
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let id = cx.tasks.submit(plan, Priority::User);
    for from in &dropped {
        cx.state.marks.remove(from);
    }
    id
}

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
fn fill_register(cx: &mut CmdCtx, cut: bool, clipboard: &dyn Clipboard) -> Outcome {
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
        if new_name.is_empty()
            || new_name == "."
            || new_name == ".."
            || new_name.contains('/')
        {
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
fn trash_files_dir() -> Option<Location> {
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    trash_files_dir_of(xdg.as_deref(), home.as_deref())
}

/// Build the trash `files` location from two environment values (R-115).
fn trash_files_dir_of(xdg: Option<&OsStr>, home: Option<&OsStr>) -> Option<Location> {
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
fn paste(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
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

/// Revert the newest completed operation (R-128).
///
/// The default chord `u` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileUndo;

impl Command for FileUndo {
    fn id(&self) -> CommandId {
        CommandId("file:undo")
    }

    fn title(&self) -> &'static str {
        "Undo"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["u"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        undo_step(cx, false)
    }
}

/// Apply the newest undone operation again (R-128).
///
/// The default chord `Ctrl+Shift+Z` lives in `keymap.toml` and in design
/// section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileRedo;

impl Command for FileRedo {
    fn id(&self) -> CommandId {
        CommandId("file:redo")
    }

    fn title(&self) -> &'static str {
        "Redo"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+Shift+Z"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        undo_step(cx, true)
    }
}

/// Open or close the undo history overlay (R-129).
///
/// The default chord `,H` lives in `keymap.toml` and in design section 9.1.
/// The rows stay in `AppState.undo`, and the view draws them (W4-T3).
#[derive(Clone, Copy, Debug, Default)]
pub struct UndoHistory;

impl Command for UndoHistory {
    fn id(&self) -> CommandId {
        CommandId("undo:history")
    }

    fn title(&self) -> &'static str {
        "Undo history"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",H"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if !refresh_undo(cx) {
            return Outcome::rejected("the app holds no undo journal");
        }
        cx.state.undo_history_open = !cx.state.undo_history_open;
        Outcome::Handled
    }
}

/// The ordered record ids of one history walk (R-129).
///
/// An undo walk takes done records from the newest one down. A redo walk
/// takes undone records from the oldest one up. The result holds at most
/// `steps` ids.
pub fn history_walk_ids(state: &UndoState, redo: bool, steps: usize) -> Vec<u64> {
    if redo {
        state.redos.iter().rev().take(steps).copied().collect()
    } else {
        state
            .records
            .iter()
            .rev()
            .filter(|record| record.state == bower_fs::undo::JournalState::Done)
            .take(steps)
            .map(|record| record.id)
            .collect()
    }
}

/// Clear the pending history walk (R-129).
fn clear_undo_walk(state: &mut AppState) {
    state.pending_undo_walk.clear();
    state.pending_undo_redo = false;
    state.pending_undo_task = None;
}

/// Run one undo or redo step, or run the next step of an open history walk
/// (R-128, R-129).
///
/// The call reads the newest record, runs its action, and then moves the
/// record state. A refused step changes no record. A failed walk step clears
/// the walk.
fn undo_step(cx: &mut CmdCtx, redo: bool) -> Outcome {
    undo_step_with_elevated(cx, redo, None)
}

/// Run one undo or redo step with an optional elevated storage (R-128,
/// R-129).
///
/// `elevated_storage` lets a test inject a fake backend. A `None` value builds
/// `ElevatedStorage::new()` only when the record is elevated.
fn undo_step_with_elevated(
    cx: &mut CmdCtx,
    redo: bool,
    elevated_storage: Option<Arc<dyn Storage>>,
) -> Outcome {
    if cx
        .tasks
        .snapshot()
        .iter()
        .any(|view| view.state == TaskState::Running)
    {
        return Outcome::rejected("a task runs, so the journal stays unchanged");
    }
    if !refresh_undo(cx) {
        clear_undo_walk(cx.state);
        return Outcome::rejected("the app holds no undo journal");
    }
    if cx.state.pending_undo_walk.is_empty() {
        return one_undo_step(cx, redo, None, elevated_storage.as_ref()).0;
    }
    let walk_redo = cx.state.pending_undo_redo;
    let storage = elevated_storage;
    loop {
        let Some(expected) = cx.state.pending_undo_walk.first().copied() else {
            clear_undo_walk(cx.state);
            return Outcome::Handled;
        };
        let (outcome, task) = one_undo_step(cx, walk_redo, Some(expected), storage.as_ref());
        if !matches!(outcome, Outcome::Handled) {
            clear_undo_walk(cx.state);
            return outcome;
        }
        cx.state.pending_undo_walk.remove(0);
        if cx.state.pending_undo_walk.is_empty() {
            // The walk is done. A task of the last step may still run.
            cx.state.pending_undo_redo = false;
            cx.state.pending_undo_task = None;
            return Outcome::Handled;
        }
        if let Some(task) = task {
            // A task runs now, so the task tick starts the next step.
            cx.state.pending_undo_task = Some(task);
            return Outcome::Handled;
        }
    }
}

/// Run one undo or redo step and answer its outcome and its plan task
/// (R-128, R-129).
///
/// `expected` is the record id of a history walk. A different record stops
/// the walk, because the journal changed during the walk.
fn one_undo_step(
    cx: &mut CmdCtx,
    redo: bool,
    expected: Option<u64>,
    elevated_storage: Option<&Arc<dyn Storage>>,
) -> (Outcome, Option<TaskId>) {
    let step = if redo {
        redo_last(&cx.state.undo, &**cx.storage)
    } else {
        undo_last(&cx.state.undo, &**cx.storage)
    };
    let Some(step) = step else {
        let outcome = Outcome::rejected(if redo {
            "the journal holds no operation to redo"
        } else {
            "the journal holds no operation to undo"
        });
        return (outcome, None);
    };
    if let Some(expected) = expected
        && step.id != expected
    {
        return (
            Outcome::rejected("the journal changed during the history walk"),
            None,
        );
    }
    let mut task = None;
    let label = if redo { "file:redo" } else { "file:undo" };
    let outcome = match &step.action {
        UndoAction::Plan(plan) => {
            let storage = undo_step_storage(cx, elevated_storage, step.id);
            task = Some(
                cx.tasks
                    .submit_step_with_storage(plan.clone(), Priority::User, storage),
            );
            Outcome::Handled
        }
        UndoAction::RestoreTrash { items } => {
            // The restore runs on a task, so the pane reload and the notice
            // follow the task path (R-128, N-16).
            let plan = Plan {
                kind: PlanKind::RestoreTrash,
                items: items
                    .iter()
                    .map(|at| PlanItem {
                        from: at.clone(),
                        to: at.clone(),
                        policy: ConflictPolicy::Replace,
                    })
                    .collect(),
                total_bytes: None,
            };
            let storage = undo_step_storage(cx, elevated_storage, step.id);
            task = Some(
                cx.tasks
                    .submit_step_with_storage(plan, Priority::User, storage),
            );
            Outcome::Handled
        }
        UndoAction::SetMode { items } => {
            let storage = undo_step_storage(cx, elevated_storage, step.id);
            write_modes(cx, label, items, storage);
            Outcome::Handled
        }
        UndoAction::SetOwner { items } => {
            let storage = undo_step_storage(cx, elevated_storage, step.id);
            write_owners(cx, label, items, storage);
            Outcome::Handled
        }
        UndoAction::SetTimes { items } => {
            let storage = undo_step_storage(cx, elevated_storage, step.id);
            write_times(cx, label, items, storage);
            Outcome::Handled
        }
        UndoAction::Refused { reason } => Outcome::rejected(reason.clone()),
        UndoAction::None => Outcome::rejected("the record holds no path that the step can act on"),
    };
    if !matches!(outcome, Outcome::Handled) {
        return (outcome, task);
    }
    let state = &mut *cx.state;
    let moved = cx.tasks.with_journal(|journal| {
        if redo {
            state.undo.mark_done(journal, step.id)
        } else {
            state.undo.mark_undone(journal, step.id)
        }
    });
    let outcome = match moved {
        None => Outcome::rejected("the app holds no undo journal"),
        Some(Ok(())) => Outcome::Handled,
        Some(Err(error)) => Outcome::rejected(error.to_string()),
    };
    (outcome, task)
}

/// The storage of one undo or redo step (R-128, R-139).
///
/// An elevated record uses the elevated storage. A normal record uses the
/// user storage.
fn undo_step_storage(
    cx: &CmdCtx,
    elevated_storage: Option<&Arc<dyn Storage>>,
    id: u64,
) -> Arc<dyn Storage> {
    let elevated = cx
        .state
        .undo
        .records
        .iter()
        .find(|record| record.id == id)
        .is_some_and(|record| record.elevated);
    if elevated {
        match elevated_storage {
            Some(storage) => Arc::clone(storage),
            None => Arc::new(ElevatedStorage::new()),
        }
    } else {
        Arc::clone(cx.storage)
    }
}

/// Refresh the undo view from the engine journal (R-128).
///
/// A record that the view does not hold means that a new operation completed,
/// so the redo stack clears (D-104). The result is false when the app holds no
/// journal.
fn refresh_undo(cx: &mut CmdCtx) -> bool {
    let Some(records) = cx.tasks.journal_records() else {
        return false;
    };
    let new_operation = records.iter().any(|record| {
        !cx.state
            .undo
            .records
            .iter()
            .any(|held| held.id == record.id)
    });
    cx.state.undo.records = records;
    if new_operation {
        cx.state.undo.redos.clear();
    }
    true
}

/// Write the modes of one record on a worker (R-137).
///
/// The write runs on a worker, so the UI thread waits for no file call.
fn write_modes(cx: &CmdCtx, label: &'static str, items: &[ModeChange], storage: Arc<dyn Storage>) {
    let items = items.to_vec();
    cx.tasks.submit_blocking(
        label,
        Priority::User,
        Box::new(move || {
            for item in &items {
                storage.set_perms(&item.at, item.old)?;
            }
            Ok(String::new())
        }),
    );
}

/// Write the owners and groups of one record on a worker (R-137).
///
/// The write runs on a worker, so the UI thread waits for no file call.
fn write_owners(
    cx: &CmdCtx,
    label: &'static str,
    items: &[OwnerChange],
    storage: Arc<dyn Storage>,
) {
    let items = items.to_vec();
    cx.tasks.submit_blocking(
        label,
        Priority::User,
        Box::new(move || {
            for item in &items {
                storage.set_owner(&item.at, item.uid, item.gid)?;
            }
            Ok(String::new())
        }),
    );
}

/// Write the times of one record on a worker (R-137).
///
/// The write runs on a worker, so the UI thread waits for no file call.
fn write_times(cx: &CmdCtx, label: &'static str, items: &[TimesChange], storage: Arc<dyn Storage>) {
    let items = items.to_vec();
    cx.tasks.submit_blocking(
        label,
        Priority::User,
        Box::new(move || {
            for item in &items {
                let atime = time_of(item.atime_ns);
                let mtime = time_of(item.mtime_ns);
                storage.set_times(&item.at, atime, mtime)?;
            }
            Ok(String::new())
        }),
    );
}

/// The time of one journal value (R-137).
///
/// A value of zero or less names no time, so the write keeps the time that the
/// entry holds.
fn time_of(ns: i128) -> Option<SystemTime> {
    let ns = u64::try_from(ns).ok()?;
    (ns > 0).then(|| SystemTime::UNIX_EPOCH + Duration::from_nanos(ns))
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

/// Open a tab at the directory of the active pane (R-43).
///
/// The default chord `t` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabNew;

impl Command for TabNew {
    fn id(&self) -> CommandId {
        CommandId("tab:new")
    }

    fn title(&self) -> &'static str {
        "New tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["t", "Ctrl+w t n"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let id = tabs::next_id(cx.state);
        let Some(index) = tabs::duplicate(cx.state, id) else {
            return Outcome::rejected("the tab list holds no tab");
        };
        // The new tab reads the directory of the tab that it copies, so it
        // draws real rows (R-95).
        let pane = cx.state.tabs[index].focus;
        read_pane(cx, pane);
        Outcome::Handled
    }
}

/// Close the active tab (R-43).
///
/// The default chord `q` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabClose;

impl Command for TabClose {
    fn id(&self) -> CommandId {
        CommandId("tab:close")
    }

    fn title(&self) -> &'static str {
        "Close tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["q", "Ctrl+w t q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let active = cx.state.active;
        if tabs::close(cx.state, active) {
            Outcome::Handled
        } else {
            Outcome::rejected("the last tab stays open")
        }
    }
}

/// Close every tab except the active one (R-94).
#[derive(Clone, Copy, Debug, Default)]
pub struct TabCloseOthers;

impl Command for TabCloseOthers {
    fn id(&self) -> CommandId {
        CommandId("tab:close-others")
    }

    fn title(&self) -> &'static str {
        "Close other tabs"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w t Q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::close_others(cx.state);
        Outcome::Handled
    }
}

/// Ask for a new title of the active tab (R-43, R-56).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabRename;

impl Command for TabRename {
    fn id(&self) -> CommandId {
        CommandId("tab:rename")
    }

    fn title(&self) -> &'static str {
        "Rename tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["r", "Ctrl+w t r"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let title = cx
            .state
            .active_tab()
            .map(|tab| tab.title.clone())
            .unwrap_or_default();
        let name = match cx.ask("Tab name", &title) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let index = cx.state.active;
        if tabs::rename(cx.state, index, &name) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab is gone")
        }
    }
}

/// Swap the active tab with the next tab (R-43).
///
/// The default chord `x` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabSwap;

impl Command for TabSwap {
    fn id(&self) -> CommandId {
        CommandId("tab:swap")
    }

    fn title(&self) -> &'static str {
        "Swap tabs"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["x", "Ctrl+w x"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let len = cx.state.tabs.len();
        if len < 2 {
            return Outcome::rejected("the tab list holds no second tab");
        }
        let active = cx.state.active;
        let other = (active + 1) % len;
        tabs::swap(cx.state, active, other);
        Outcome::Handled
    }
}

/// Make the tab after the active tab active (R-43).
///
/// The default chord `]` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabNext;

impl Command for TabNext {
    fn id(&self) -> CommandId {
        CommandId("tab:next")
    }

    fn title(&self) -> &'static str {
        "Next tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["]", "Ctrl+Shift+L"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::next(cx.state);
        Outcome::Handled
    }
}

/// Make the tab before the active tab active (R-43).
///
/// The default chord `[` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabPrev;

impl Command for TabPrev {
    fn id(&self) -> CommandId {
        CommandId("tab:prev")
    }

    fn title(&self) -> &'static str {
        "Previous tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["[", "Ctrl+Shift+H"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::prev(cx.state);
        Outcome::Handled
    }
}

/// Make the tab at the select index active (R-43, R-56).
///
/// The default chords `1` to `9` live in `keymap.toml` and in design section
/// 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabSelect;

impl Command for TabSelect {
    fn id(&self) -> CommandId {
        CommandId("tab:select")
    }

    fn title(&self) -> &'static str {
        "Select a tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4",
            "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9",
        ]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let index = cx.state.tab_select;
        if tabs::activate(cx.state, index) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab list holds no tab at the index")
        }
    }
}

/// The index of the favorite row at the sidebar cursor and its name.
///
/// The index counts only the favorite rows, in draw order. A fixed row gives
/// `None` (R-7).
fn favorite_at_cursor(state: &AppState) -> Option<(usize, String)> {
    let place = state.sidebar.places.get(state.sidebar.cursor)?;
    if place.kind != PlaceKind::Favorite {
        return None;
    }
    let index = state.sidebar.places[..state.sidebar.cursor]
        .iter()
        .filter(|place| place.kind == PlaceKind::Favorite)
        .count();
    Some((index, place.name.clone()))
}

/// The number of favorite rows in the sidebar.
fn favorite_count(state: &AppState) -> usize {
    state
        .sidebar
        .places
        .iter()
        .filter(|place| place.kind == PlaceKind::Favorite)
        .count()
}

/// The directory name of the focused pane (R-7).
fn focused_dir_name(state: &AppState) -> Option<String> {
    let id = state.focused_pane()?;
    let pane = state.active_tab()?.panes.get(&id)?;
    Some(match pane.at.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => pane.at.to_string(),
    })
}

/// Ask for a name and add the focused pane directory as a favorite (R-7).
///
/// The default chord `Ctrl+w a` lives in `keymap.toml` and in design section
/// 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteAdd;

impl Command for FavoriteAdd {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-add")
    }

    fn title(&self) -> &'static str {
        "Add a favorite"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w a"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(name) = focused_dir_name(cx.state) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        let name = match cx.ask("Favorite name", &name) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let Some(at) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        if sidebar::add_favorite(&mut cx.state.sidebar, &name, &at) {
            Outcome::Handled
        } else {
            Outcome::rejected("the place is already a favorite")
        }
    }
}

/// Drop the favorite row at the sidebar cursor (R-7).
///
/// The default chord `d` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteRemove;

impl Command for FavoriteRemove {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-remove")
    }

    fn title(&self) -> &'static str {
        "Remove a favorite"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["d"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        if sidebar::remove_favorite(&mut cx.state.sidebar, index).is_some() {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Ask for a new name of the favorite row at the sidebar cursor (R-7).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteRename;

impl Command for FavoriteRename {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-rename")
    }

    fn title(&self) -> &'static str {
        "Rename a favorite"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["r"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((_, name)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let name = match cx.ask("Favorite name", &name) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        if sidebar::rename_favorite(&mut cx.state.sidebar, index, &name) {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Move the favorite row at the sidebar cursor one place up (R-7).
///
/// The default chord `K` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteMoveUp;

impl Command for FavoriteMoveUp {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-move-up")
    }

    fn title(&self) -> &'static str {
        "Move up"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["K"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let to = index.saturating_sub(1);
        if sidebar::move_favorite(&mut cx.state.sidebar, index, to) {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Move the favorite row at the sidebar cursor one place down (R-7).
///
/// The default chord `J` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteMoveDown;

impl Command for FavoriteMoveDown {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-move-down")
    }

    fn title(&self) -> &'static str {
        "Move down"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["J"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let last = favorite_count(cx.state).saturating_sub(1);
        let to = (index + 1).min(last);
        if sidebar::move_favorite(&mut cx.state.sidebar, index, to) {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Open or close the command palette (R-42, R-70).
///
/// The palette reads its query and its cursor from the state, so a test walks
/// it with no window. Opening the palette clears the query and the cursor, and
/// closes the task list, because one overlay holds the keyboard at a time
/// (R-88).
#[derive(Clone, Copy, Debug, Default)]
pub struct AppPalette;

impl Command for AppPalette {
    fn id(&self) -> CommandId {
        CommandId("app:palette")
    }

    fn title(&self) -> &'static str {
        "Command palette"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[":"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.palette_open = !cx.state.palette_open;
        if cx.state.palette_open {
            cx.state.palette_query.clear();
            cx.state.palette_cursor = 0;
            cx.state.tasks_open = false;
        }
        Outcome::Handled
    }
}

/// Open the context menu at its first row (R-40, R-143).
///
/// The default chord `Ctrl+Shift+M` lives in `keymap.toml` and in design
/// section 9.1. The context menu reads the state flags and the focused pane on
/// each draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputContextMenu;

impl Command for InputContextMenu {
    fn id(&self) -> CommandId {
        CommandId("input:context-menu")
    }

    fn title(&self) -> &'static str {
        "Context menu"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+Shift+M"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.menu_open = true;
        cx.state.menu_cursor = 0;
        Outcome::Handled
    }
}

/// The app commands that wave 8 ships (design section 9.1).
///
/// The list stays apart from the other lists, so each earlier list keeps its
/// size. The catalog keeps the chords of these two ids (D-29).
pub fn app_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(AppShell),
        Box::new(AppTerminal),
        Box::new(AppPalette),
        Box::new(InputContextMenu),
        Box::new(AppQuit),
    ]
}

/// Quit the app (R-42).
///
/// The command sets a flag. The window closes on the next frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppQuit;

impl Command for AppQuit {
    fn id(&self) -> CommandId {
        CommandId("app:quit")
    }

    fn title(&self) -> &'static str {
        "Quit"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.quit_requested = true;
        Outcome::Handled
    }
}

/// Ask for a shell command and run it in the pane directory (R-37).
///
/// The command text arrives from the palette input row (R-70). The view calls
/// `shell_spec` with the typed text after the row accepts it. The call takes
/// the template from the `[shell]` section of `config.toml`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppShell;

impl Command for AppShell {
    fn id(&self) -> CommandId {
        CommandId("app:shell")
    }

    fn title(&self) -> &'static str {
        "Shell command"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if root_mode_pane(cx.state) {
            return Outcome::rejected("root mode refuses a shell");
        }
        if cx.shell_template.is_empty() {
            return Outcome::rejected("the config holds no command");
        }
        let command = match cx.ask("Shell command", cx.shell_template) {
            Ok(command) => command,
            Err(need) => return need,
        };
        if command.trim().is_empty() {
            return Outcome::rejected("the command is empty");
        }
        let Some(dir) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        cx.state.open_request = Some(process::spec_of(&command, &working_dir(&dir)));
        Outcome::Handled
    }
}

/// Start the user terminal in the pane directory (R-37, D-16).
///
/// The call takes the template from the `[terminal]` section of `config.toml`.
/// It starts the child and waits for nothing (design section 21).
#[derive(Clone, Copy, Debug, Default)]
pub struct AppTerminal;

impl Command for AppTerminal {
    fn id(&self) -> CommandId {
        CommandId("app:terminal")
    }

    fn title(&self) -> &'static str {
        "Terminal"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if root_mode_pane(cx.state) {
            return Outcome::rejected("root mode refuses a terminal");
        }
        if cx.terminal_template.is_empty() {
            return Outcome::rejected("the config holds no command");
        }
        let Some(dir) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        match process::spawn(&process::spec_of(cx.terminal_template, &working_dir(&dir))) {
            Ok(()) => Outcome::Handled,
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }
}

/// Describe the shell child of one typed command (R-37, R-70).
///
/// The view calls this function with the typed text and the pane directory.
pub fn shell_spec(template: &str, dir: &Location) -> ProcessSpec {
    process::spec_of(template, dir)
}

/// The file commands that wave 4 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn file_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FileYank),
        Box::new(FileCut),
        Box::new(FilePaste),
        Box::new(ClipboardClear),
        Box::new(FileDuplicate),
        Box::new(FileTrash),
        Box::new(FileRename),
        Box::new(PasteCopy),
        Box::new(PasteMove),
        Box::new(FileUndo),
        Box::new(FileRedo),
        Box::new(UndoHistory),
    ]
}

/// The select commands that wave 4 ships (R-118).
///
/// The three commands of the initial table stay in `nav_commands`. This list
/// holds the new mark commands, so the wave 4 list keeps its size.
pub fn select_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(SelectAll),
        Box::new(SelectNone),
        Box::new(SelectInvert),
        Box::new(SelectGlob),
        Box::new(SelectSameExt),
    ]
}

/// The create and opener commands that wave 8 ships (design section 9.1).
///
/// The list stays apart from `file_commands`, so the wave 4 list keeps its
/// size. The catalog keeps the chords of these five ids (D-29).
pub fn create_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FileCreateDir),
        Box::new(FileCreateFile),
        Box::new(FileCreateSymlink),
        Box::new(FileCreateHardlink),
        Box::new(FileOpenWith),
    ]
}

/// The commands that wave 4 ships.
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn task_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(TaskList), Box::new(TaskCancel)]
}

/// The tab commands that wave 5 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn tab_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(TabNew),
        Box::new(TabClose),
        Box::new(TabCloseOthers),
        Box::new(TabRename),
        Box::new(TabSwap),
        Box::new(TabNext),
        Box::new(TabPrev),
        Box::new(TabSelect),
    ]
}

/// The sidebar commands that wave 5 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
/// Move the sidebar cursor one row down (R-6).
///
/// The command acts only when the sidebar holds the focus, so the pane `j`
/// and the sidebar `j` stay apart (D-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SidebarCursorDown;

impl Command for SidebarCursorDown {
    fn id(&self) -> CommandId {
        CommandId("sidebar:cursor-down")
    }

    fn title(&self) -> &'static str {
        "Next place"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["j"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_sidebar(cx, 1)
    }
}

/// Move the sidebar cursor one row up (R-6).
#[derive(Clone, Copy, Debug, Default)]
pub struct SidebarCursorUp;

impl Command for SidebarCursorUp {
    fn id(&self) -> CommandId {
        CommandId("sidebar:cursor-up")
    }

    fn title(&self) -> &'static str {
        "Previous place"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["k"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_sidebar(cx, -1)
    }
}

fn step_sidebar(cx: &mut CmdCtx, step: i32) -> Outcome {
    if cx.state.focus != FocusId::Sidebar {
        return Outcome::rejected("the sidebar holds no focus");
    }
    let last = cx.state.sidebar.places.len().saturating_sub(1);
    let cursor = cx.state.sidebar.cursor as i32 + step;
    cx.state.sidebar.cursor = cursor.clamp(0, last as i32) as usize;
    Outcome::Handled
}

/// Open the place under the sidebar cursor in the focused pane (R-8).
#[derive(Clone, Copy, Debug, Default)]
pub struct SidebarGoto;

impl Command for SidebarGoto {
    fn id(&self) -> CommandId {
        CommandId("sidebar:goto")
    }

    fn title(&self) -> &'static str {
        "Open the place"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["l", "Enter"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(place) = cx.state.sidebar.current() else {
            return Outcome::rejected("the sidebar holds no row");
        };
        let at = place.at.clone();
        let listing = match cx.storage.read_dir(&at) {
            Ok(listing) => listing,
            Err(error) => return Outcome::rejected(error.message),
        };
        let Some(tab) = cx.state.active_tab_mut() else {
            return Outcome::rejected("the tab is gone");
        };
        let Some(pane) = tab.panes.get_mut(&tab.focus) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.move_to(at, listing);
        cx.state.focus = FocusId::Pane(tab.focus);
        Outcome::Handled
    }
}

pub fn sidebar_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FavoriteAdd),
        Box::new(FavoriteRemove),
        Box::new(FavoriteRename),
        Box::new(FavoriteMoveUp),
        Box::new(FavoriteMoveDown),
        Box::new(SidebarCursorDown),
        Box::new(SidebarCursorUp),
        Box::new(SidebarGoto),
    ]
}

/// The view commands that wave 8 ships (design section 9.1).
///
/// The catalog holds the chords of these eight ids (D-29), so `default_keys`
/// stays empty here.
pub fn view_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(SortName),
        Box::new(SortSize),
        Box::new(SortMtime),
        Box::new(SortExt),
        Box::new(SortReverse),
        Box::new(ViewFilter),
        Box::new(ToggleHidden),
        Box::new(CycleLinemode),
    ]
}

/// The preview command that wave 3 ships (design section 9.1, D-80).
///
/// The catalog holds the `l` and `Right` chords, so `default_keys` names the
/// same pair here.
pub fn preview_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(PreviewOpen)]
}

/// The focused pane of the active tab (design section 3.4).
fn focused_pane(state: &mut AppState) -> Option<&mut Pane> {
    // A pane command acts only when a pane holds the focus, so `j` on the
    // sidebar moves the sidebar and not a hidden pane (R-13, D-32).
    let FocusId::Pane(id) = state.focus else {
        return None;
    };
    state.active_tab_mut()?.panes.get_mut(&id)
}

/// Sort the focused pane on one key and build its rows (R-32).
fn set_sort(cx: &mut CmdCtx, key: SortKey) -> Outcome {
    let Some(pane) = focused_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.sort = key;
    pane.resort();
    Outcome::Handled
}

/// Sort the focused pane by name (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortName;

impl Command for SortName {
    fn id(&self) -> CommandId {
        CommandId("view:sort-name")
    }

    fn title(&self) -> &'static str {
        "Sort by name"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Name)
    }
}

/// Sort the focused pane by size (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortSize;

impl Command for SortSize {
    fn id(&self) -> CommandId {
        CommandId("view:sort-size")
    }

    fn title(&self) -> &'static str {
        "Sort by size"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Size)
    }
}

/// Sort the focused pane by modification time (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortMtime;

impl Command for SortMtime {
    fn id(&self) -> CommandId {
        CommandId("view:sort-mtime")
    }

    fn title(&self) -> &'static str {
        "Sort by time"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Mtime)
    }
}

/// Sort the focused pane by extension (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortExt;

impl Command for SortExt {
    fn id(&self) -> CommandId {
        CommandId("view:sort-ext")
    }

    fn title(&self) -> &'static str {
        "Sort by extension"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Ext)
    }
}

/// Reverse the order of the focused pane (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortReverse;

impl Command for SortReverse {
    fn id(&self) -> CommandId {
        CommandId("view:sort-reverse")
    }

    fn title(&self) -> &'static str {
        "Reverse the order"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.reverse = !pane.reverse;
        pane.resort();
        Outcome::Handled
    }
}

/// Ask for a glob pattern for the focused pane (R-33).
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewFilter;

impl Command for ViewFilter {
    fn id(&self) -> CommandId {
        CommandId("view:filter")
    }

    fn title(&self) -> &'static str {
        "Filter"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let pattern = match cx.ask("Filter pattern", "") {
            Ok(pattern) => pattern,
            Err(need) => return need,
        };
        match apply_filter(cx.state, &pattern) {
            Ok(()) => Outcome::Handled,
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }
}

/// Apply one glob pattern to the focused pane (R-33).
///
/// An empty pattern drops the filter. Any other pattern parses first, so a bad
/// pattern gives its error and leaves the pane unchanged.
pub fn apply_filter(state: &mut AppState, pattern: &str) -> bower_shared::Result<()> {
    let Some(pane) = focused_pane(state) else {
        return Err(BowerError::new(ErrorKind::NotFound, "the pane is gone"));
    };
    if pattern.is_empty() {
        pane.filter = None;
        pane.resort();
        return Ok(());
    }
    let glob = Glob::parse(pattern)?;
    pane.filter = Some(glob);
    pane.resort();
    Ok(())
}

/// Show or hide the hidden rows of the focused pane (R-35).
#[derive(Clone, Copy, Debug, Default)]
pub struct ToggleHidden;

impl Command for ToggleHidden {
    fn id(&self) -> CommandId {
        CommandId("view:toggle-hidden")
    }

    fn title(&self) -> &'static str {
        "Hidden files"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[".", ", h"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.show_hidden = !pane.show_hidden;
        pane.resort();
        Outcome::Handled
    }
}

/// Walk the row columns of every pane (R-35).
#[derive(Clone, Copy, Debug, Default)]
pub struct CycleLinemode;

impl Command for CycleLinemode {
    fn id(&self) -> CommandId {
        CommandId("view:cycle-linemode")
    }

    fn title(&self) -> &'static str {
        "Row columns"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.linemode = match cx.state.linemode {
            LineMode::Name => LineMode::Permissions,
            LineMode::Permissions => LineMode::Size,
            LineMode::Size => LineMode::Time,
            LineMode::Time => LineMode::Name,
        };
        Outcome::Handled
    }
}

// The navigation commands of wave 9. The catalog holds the same chords, so a
// reset writes the design text (R-48, D-38).

/// One cursor move inside the focused pane (R-3).
#[derive(Clone, Copy, Debug)]
enum CursorStep {
    Down,
    Up,
    Top,
    Bottom,
    PageDown,
    PageUp,
}

/// Move the cursor of the focused pane and keep it inside the row count.
fn step_cursor(cx: &mut CmdCtx, step: CursorStep) -> Outcome {
    let rows = cx.state.page_rows;
    let Some(pane) = focused_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    let last = pane.listing.entries.len().saturating_sub(1);
    pane.cursor = match step {
        CursorStep::Down => (pane.cursor + 1).min(last),
        CursorStep::Up => pane.cursor.saturating_sub(1),
        CursorStep::Top => 0,
        CursorStep::Bottom => last,
        CursorStep::PageDown => pane.cursor.saturating_add(rows).min(last),
        CursorStep::PageUp => pane.cursor.saturating_sub(rows),
    };
    Outcome::Handled
}

/// Move the cursor of the focused pane one row down (R-3).
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorDown;

impl Command for CursorDown {
    fn id(&self) -> CommandId {
        CommandId("cursor:down")
    }

    fn title(&self) -> &'static str {
        "Down"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["j", "Down"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Down)
    }
}

/// Move the cursor of the focused pane one row up (R-3).
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorUp;

impl Command for CursorUp {
    fn id(&self) -> CommandId {
        CommandId("cursor:up")
    }

    fn title(&self) -> &'static str {
        "Up"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["k", "Up"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Up)
    }
}

/// Put the cursor of the focused pane on the first row (R-3).
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorTop;

impl Command for CursorTop {
    fn id(&self) -> CommandId {
        CommandId("cursor:top")
    }

    fn title(&self) -> &'static str {
        "Top"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["gg"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Top)
    }
}

/// Put the cursor of the focused pane on the last row (R-3).
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorBottom;

impl Command for CursorBottom {
    fn id(&self) -> CommandId {
        CommandId("cursor:bottom")
    }

    fn title(&self) -> &'static str {
        "Bottom"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["G"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Bottom)
    }
}

/// Move the cursor of the focused pane down by one page (R-3).
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorPageDown;

impl Command for CursorPageDown {
    fn id(&self) -> CommandId {
        CommandId("cursor:page-down")
    }

    fn title(&self) -> &'static str {
        "Page down"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+d", "PageDown"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::PageDown)
    }
}

/// Move the cursor of the focused pane up by one page (R-3).
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorPageUp;

impl Command for CursorPageUp {
    fn id(&self) -> CommandId {
        CommandId("cursor:page-up")
    }

    fn title(&self) -> &'static str {
        "Page up"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+u", "PageUp"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::PageUp)
    }
}

/// The place and the kind of the entry under the focused cursor.
pub(crate) fn cursor_entry(state: &AppState) -> Option<(Location, Kind)> {
    let pane = state.active_tab()?.focused()?;
    let entry = pane.current()?;
    Some((pane.at.join(&entry.name), entry.kind))
}

/// Read one place through the storage seam and move the focused pane to it.
pub(crate) fn move_pane(cx: &mut CmdCtx, to: Location) -> Outcome {
    let listing = match cx.storage.read_dir(&to) {
        Ok(listing) => listing,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    let Some(pane) = focused_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.move_to(to, listing);
    Outcome::Handled
}

/// Move the focused pane to a place that the history answers (R-10).
///
/// `Pane::move_to` records the place that the pane leaves and clears the
/// forward stack. The history step already moves both stacks, so this call
/// gives them back after the move.
fn history_move(cx: &mut CmdCtx, to: Location) -> Outcome {
    let listing = match cx.storage.read_dir(&to) {
        Ok(listing) => listing,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    let Some(pane) = focused_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    let history = std::mem::take(&mut pane.history);
    pane.move_to(to, listing);
    pane.history = history;
    Outcome::Handled
}

/// The shell text of one path. A path outside the plain set takes single quotes.
///
/// The call takes no path with a single quote. The caller rejects that path
/// first, so the quoted text holds no quote character.
fn shell_path(path: &str) -> String {
    let plain = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@,:%=".contains(c));
    if plain {
        path.to_string()
    } else {
        format!("'{path}'")
    }
}

/// Ask the view to open one file (R-36, D-43).
///
/// The call reads the `[opener]` rules. A matching rule gives the command
/// text. No matching rule gives `xdg-open`. The call stores the description
/// in `open_request`, so a test runs with no child process. `temp` is true
/// when `at` is the runtime temp file of an archive entry (R-124).
fn open_entry(cx: &mut CmdCtx, at: &Location, temp: bool) -> Outcome {
    let path = at.to_string();
    if path.contains('\'') {
        return Outcome::rejected("the path holds a quote character");
    }
    let cwd = at.parent().unwrap_or_else(|| at.clone()).path;
    let suffix = at.path.extension().and_then(|extension| extension.to_str());
    let mut request = match opener::resolve(cx.opener_rules, suffix, None) {
        Some(open) => match OpenAction::of(&open, &shell_path(&path)) {
            OpenAction::SelfOpen => return Outcome::rejected("the entry is a directory"),
            OpenAction::Run(text) => ProcessSpec {
                program: "sh".to_string(),
                args: vec!["-c".to_string(), text],
                cwd,
                mode: SpawnMode::Detached,
                temp_path: None,
            },
        },
        None => ProcessSpec {
            program: "sh".to_string(),
            args: vec![
                "-c".to_string(),
                "xdg-open \"$1\"".to_string(),
                "sh".to_string(),
                path,
            ],
            cwd,
            mode: SpawnMode::Detached,
            temp_path: None,
        },
    };
    if temp {
        request.temp_path = Some(at.path.clone());
    }
    cx.state.open_request = Some(request);
    Outcome::Handled
}

/// Open one entry inside an archive (R-124, N-22).
///
/// The call writes the entry to a runtime temp file and starts the opener on
/// that path. The app keeps the file until the next start (D-118).
fn open_archive_entry(cx: &mut CmdCtx, at: &Location) -> Outcome {
    let temp = match preview::extract_temp(cx.storage.as_ref(), at, cx.preview.archive_max_bytes) {
        Ok(temp) => temp,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    open_entry(cx, &temp, true)
}

/// Submit one `Extract` plan for the archive file `at` (R-98, D-103).
///
/// The call starts no child. The task engine runs the plan. The `[archive]`
/// table names the top of the archive in a later wave.
fn extract_archive(cx: &mut CmdCtx, at: Location) -> Outcome {
    let item = PlanItem {
        from: at.clone(),
        to: extract_target(&at),
        policy: ConflictPolicy::Replace,
    };
    let plan = Plan {
        kind: PlanKind::Extract,
        items: vec![item],
        total_bytes: None,
    };
    cx.tasks.submit(plan, Priority::User);
    Outcome::Handled
}

/// The folder that receives the entries of the archive `at` (R-98).
///
/// The call extracts beside the archive, the default of the `[archive]` table
/// (`extract_beside = true`). A later wave reads the table and replaces this
/// helper.
pub(crate) fn extract_target(at: &Location) -> Location {
    let parent = at.parent().unwrap_or_else(|| at.clone());
    let Some(stem) = at.path.file_stem().filter(|stem| !stem.is_empty()) else {
        return parent;
    };
    // `one.tar.gz` gives `one.tar` above, so a second `.tar` part goes too.
    let name = if stem
        .to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(".tar")
    {
        Path::new(stem)
            .file_stem()
            .filter(|stem| !stem.is_empty())
            .unwrap_or(stem)
    } else {
        stem
    };
    Location::new_local(parent.path.join(name))
}

/// Enter the entry under the cursor of the focused pane (R-4, R-36, R-98).
///
/// `Enter` runs the command, and `l` and `Right` run `preview:open` (D-80). A
/// directory enters, an archive file gives an `Extract` plan, and another file
/// goes to the opener rule (D-103). An entry inside an archive opens through a
/// runtime temp file (R-124).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneEnter;

impl Command for PaneEnter {
    fn id(&self) -> CommandId {
        CommandId("pane:enter")
    }

    fn title(&self) -> &'static str {
        "Enter"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Enter"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, kind)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry at the cursor");
        };
        if matches!(kind, Kind::Dir | Kind::Symlink) {
            return move_pane(cx, at);
        }
        // An entry inside an archive has no real path, so the open goes
        // through a runtime temp file (R-124, R-138).
        if in_archive(cx.state) {
            return open_archive_entry(cx, &at);
        }
        if preview::is_archive(&at) {
            return extract_archive(cx, at);
        }
        open_entry(cx, &at, false)
    }
}

/// Leave to the parent directory of the focused pane (R-4).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneParent;

impl Command for PaneParent {
    fn id(&self) -> CommandId {
        CommandId("pane:parent")
    }

    fn title(&self) -> &'static str {
        "Parent"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["h"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = cx.state.active_tab().and_then(|tab| tab.focused()) else {
            return Outcome::rejected("the pane is gone");
        };
        let at = pane.at.clone();
        // The archive root returns to the container file in its folder
        // (R-123).
        if let Scheme::Archive { container } = &at.scheme
            && at.is_root()
        {
            return move_to_container(cx, working_dir(&at), container);
        }
        let Some(parent) = at.parent() else {
            return Outcome::rejected("the pane is at the root");
        };
        move_pane(cx, parent)
    }
}

/// Move the pane to the folder of the container file and put the cursor on
/// that file (R-123).
fn move_to_container(cx: &mut CmdCtx, folder: Location, container: &Path) -> Outcome {
    let outcome = move_pane(cx, folder);
    if outcome != Outcome::Handled {
        return outcome;
    }
    let name = container.file_name();
    if let Some(pane) = focused_pane(cx.state)
        && let Some(index) = pane
            .listing
            .entries
            .iter()
            .position(|entry| Some(entry.name.as_os_str()) == name)
    {
        pane.cursor = index;
    }
    Outcome::Handled
}

/// Turn on root mode for the focused pane (R-103, R-104).
///
/// The command checks the place, and the view sends the `Probe` request on a
/// worker. A zero exit sets the flag (D-112). An archive or a remote pane
/// rejects the command, because the helper is local only.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneElevate;

impl Command for PaneElevate {
    fn id(&self) -> CommandId {
        CommandId("pane:elevate")
    }

    fn title(&self) -> &'static str {
        "Elevate the pane"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w r"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = cx.state.active_tab().and_then(Tab::focused) else {
            return Outcome::rejected("the pane is gone");
        };
        match pane.at.scheme {
            Scheme::Local => Outcome::Handled,
            Scheme::Archive { .. } => Outcome::rejected("root mode refuses an archive pane"),
            Scheme::Ssh { .. } => Outcome::rejected("root mode refuses a remote pane"),
        }
    }
}

/// Turn off root mode for the focused pane (R-103).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneDropElevation;

impl Command for PaneDropElevation {
    fn id(&self) -> CommandId {
        CommandId("pane:drop-elevation")
    }

    fn title(&self) -> &'static str {
        "Drop root mode"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w R"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = cx.state.active_tab_mut().and_then(Tab::focused_mut) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.root = false;
        Outcome::Handled
    }
}

/// The root-mode commands of wave 7 (R-103, R-104).
pub fn root_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(PaneElevate), Box::new(PaneDropElevation)]
}

/// Close the focused pane and give its space to the other pane (R-16).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneClose;

impl Command for PaneClose {
    fn id(&self) -> CommandId {
        CommandId("pane:close")
    }

    fn title(&self) -> &'static str {
        "Close pane"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w p q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        // A sidebar focus closes the focused pane of the tab, so the close
        // works from every region (R-16).
        let Some(id) = cx
            .state
            .focused_pane()
            .or_else(|| cx.state.active_tab().map(|tab| tab.focus))
        else {
            return Outcome::rejected("the pane is gone");
        };
        let Some(tab) = cx.state.active_tab_mut() else {
            return Outcome::rejected("the tab is gone");
        };
        match tab.close(id) {
            Ok(()) => {
                let focus = tab.focus;
                cx.state.focus = FocusId::Pane(focus);
                Outcome::Handled
            }
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }
}

/// Step back in the directory history of the focused pane (R-10).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneHistoryBack;

impl Command for PaneHistoryBack {
    fn id(&self) -> CommandId {
        CommandId("pane:history-back")
    }

    fn title(&self) -> &'static str {
        "Back"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["H"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let place = match cx.state.active_tab_mut().and_then(|tab| tab.focused_mut()) {
            Some(pane) => pane.step_back(),
            None => return Outcome::rejected("the pane is gone"),
        };
        let Some(place) = place else {
            return Outcome::rejected("the history holds no earlier place");
        };
        history_move(cx, place)
    }
}

/// Step forward in the directory history of the focused pane (R-10).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneHistoryForward;

impl Command for PaneHistoryForward {
    fn id(&self) -> CommandId {
        CommandId("pane:history-forward")
    }

    fn title(&self) -> &'static str {
        "Forward"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["L"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let place = match cx.state.active_tab_mut().and_then(|tab| tab.focused_mut()) {
            Some(pane) => pane.step_forward(),
            None => return Outcome::rejected("the pane is gone"),
        };
        let Some(place) = place else {
            return Outcome::rejected("the history holds no later place");
        };
        history_move(cx, place)
    }
}

/// Move the focus one region forward in the walk order (R-13, D-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusNext;

impl Command for FocusNext {
    fn id(&self) -> CommandId {
        CommandId("focus:next")
    }

    fn title(&self) -> &'static str {
        "Next region"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w f"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.focus_next();
        Outcome::Handled
    }
}

/// Move the focus across the split that holds it (R-13).
fn step_focus(cx: &mut CmdCtx, crossing: Crossing, forward: bool) -> Outcome {
    let Some(tab) = cx.state.active_tab_mut() else {
        return Outcome::rejected("the tab is gone");
    };
    if !tab.focus_step(crossing, forward) {
        return Outcome::rejected("the focus holds no second pane in that direction");
    }
    let focus = tab.focus;
    cx.state.focus = FocusId::Pane(focus);
    Outcome::Handled
}

/// Move the focus across the split and then across the regions (R-13, D-46).
///
/// A pane crosses its split first. When the split answers false, the walk of
/// `AppState::focus_order` moves one region, and the walk wraps at each end.
fn step_region(cx: &mut CmdCtx, crossing: Crossing, forward: bool) -> Outcome {
    let focus = cx.state.focus;
    if let Some(tab) = cx.state.active_tab_mut()
        && let FocusId::Pane(id) = focus
        && tab.panes.contains_key(&id)
    {
        tab.focus = id;
        if tab.focus_step(crossing, forward) {
            let focus = tab.focus;
            cx.state.focus = FocusId::Pane(focus);
            return Outcome::Handled;
        }
    }
    // A direction stops at the edge of the window. Only `focus:next` wraps
    // (R-13).
    let order = cx.state.focus_order();
    let Some(index) = cx.state.focus_index() else {
        return Outcome::rejected("the focus holds no region");
    };
    let next = if forward {
        index + 1
    } else {
        match index.checked_sub(1) {
            Some(at) => at,
            None => return Outcome::rejected("the focus holds no region in that direction"),
        }
    };
    let Some(region) = order.get(next) else {
        return Outcome::rejected("the focus holds no region in that direction");
    };
    cx.state.focus = *region;
    Outcome::Handled
}

/// Move the focus to the left region (R-13, D-46).
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusLeft;

impl Command for FocusLeft {
    fn id(&self) -> CommandId {
        CommandId("focus:left")
    }

    fn title(&self) -> &'static str {
        "Focus left"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w h", "Ctrl+h"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_region(cx, Crossing::LeftRight, false)
    }
}

/// Move the focus to the right region (R-13, D-46).
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusRight;

impl Command for FocusRight {
    fn id(&self) -> CommandId {
        CommandId("focus:right")
    }

    fn title(&self) -> &'static str {
        "Focus right"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w l", "Ctrl+l"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_region(cx, Crossing::LeftRight, true)
    }
}

/// Move the focus to the pane above (R-13).
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusUp;

impl Command for FocusUp {
    fn id(&self) -> CommandId {
        CommandId("focus:up")
    }

    fn title(&self) -> &'static str {
        "Focus up"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w k", "Ctrl+k"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_focus(cx, Crossing::UpDown, false)
    }
}

/// Move the focus to the pane below (R-13).
#[derive(Clone, Copy, Debug, Default)]
pub struct FocusDown;

impl Command for FocusDown {
    fn id(&self) -> CommandId {
        CommandId("focus:down")
    }

    fn title(&self) -> &'static str {
        "Focus down"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w j", "Ctrl+j"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_focus(cx, Crossing::UpDown, true)
    }
}

/// Read the directory of one pane of the active tab into its listing.
///
/// A new pane or a new tab starts with an empty listing, so it draws no rows
/// until this call (R-11, R-95).
fn read_pane(cx: &mut CmdCtx, id: bower_shared::PaneId) {
    let Some(at) = cx
        .state
        .active_tab()
        .and_then(|tab| tab.panes.get(&id))
        .map(|pane| pane.at.clone())
    else {
        return;
    };
    let Ok(listing) = cx.storage.read_dir(&at) else {
        return;
    };
    if let Some(pane) = cx
        .state
        .active_tab_mut()
        .and_then(|tab| tab.panes.get_mut(&id))
    {
        pane.full = std::sync::Arc::clone(&listing.entries);
        pane.listing = listing;
        pane.resort();
    }
}

/// Split the focused pane on one axis (R-11, R-15).
fn split_pane(cx: &mut CmdCtx, axis: Axis) -> Outcome {
    let result = match cx.state.active_tab_mut() {
        Some(tab) => tab.split(axis, 0.5),
        None => return Outcome::rejected("the tab is gone"),
    };
    match result {
        Ok(id) => {
            // The new pane reads the same directory, so it draws real rows and
            // not an empty list (R-11). The focus moves to the new pane, so a
            // split from the sidebar or a pane leaves the focus on a pane.
            read_pane(cx, id);
            if let Some(tab) = cx.state.active_tab_mut() {
                tab.focus = id;
            }
            cx.state.focus = FocusId::Pane(id);
            Outcome::Handled
        }
        Err(error) => Outcome::rejected(error.to_string()),
    }
}

/// Split the focused pane into two panes side by side (R-11).
#[derive(Clone, Copy, Debug, Default)]
pub struct SplitV;

impl Command for SplitV {
    fn id(&self) -> CommandId {
        CommandId("view:split-v")
    }

    fn title(&self) -> &'static str {
        "Split vertical"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w p v"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        // The divider runs down the window, so the two panes sit side by side.
        split_pane(cx, Axis::Horizontal)
    }
}

/// Stack the two panes of the focused split (R-11).
#[derive(Clone, Copy, Debug, Default)]
pub struct SplitH;

impl Command for SplitH {
    fn id(&self) -> CommandId {
        CommandId("view:split-h")
    }

    fn title(&self) -> &'static str {
        "Split horizontal"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w p s"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        // The divider runs across the window, so the two panes stack.
        split_pane(cx, Axis::Vertical)
    }
}

/// Swap the two panes of the tab (R-11).
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneSwap;

impl Command for PaneSwap {
    fn id(&self) -> CommandId {
        CommandId("pane:swap")
    }

    fn title(&self) -> &'static str {
        "Swap panes"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w p x"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        match cx.state.active_tab_mut().map(Tab::swap_panes) {
            Some(true) => Outcome::Handled,
            Some(false) => Outcome::rejected("the tab holds one pane"),
            None => Outcome::rejected("the tab is gone"),
        }
    }
}

/// Toggle the mark of the entry under the cursor (R-25, R-133).
///
/// The cursor moves one row down after the toggle, so a run of files takes
/// one key per file (D-108).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectToggle;

impl Command for SelectToggle {
    fn id(&self) -> CommandId {
        CommandId("select:toggle")
    }

    fn title(&self) -> &'static str {
        "Toggle a mark"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Space"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, _)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry at the cursor");
        };
        cx.state.marks.toggle(at);
        step_cursor(cx, CursorStep::Down)
    }
}

/// The locations of the rows of the focused pane that `keep` accepts (R-118).
fn rows_where(state: &AppState, keep: impl Fn(&Entry) -> bool) -> Vec<Location> {
    let Some(pane) = state.active_tab().and_then(Tab::focused) else {
        return Vec::new();
    };
    pane.listing
        .entries
        .iter()
        .filter(|entry| keep(entry))
        .map(|entry| pane.at.join(&entry.name))
        .collect()
}

/// Mark every location of one list (R-118).
fn mark_rows(cx: &mut CmdCtx, rows: Vec<Location>) -> Outcome {
    if rows.is_empty() {
        return Outcome::rejected("no row matches");
    }
    for at in rows {
        cx.state.marks.insert(at);
    }
    Outcome::Handled
}

/// Mark every row of the focused pane (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectAll;

impl Command for SelectAll {
    fn id(&self) -> CommandId {
        CommandId("select:all")
    }

    fn title(&self) -> &'static str {
        "Mark every row"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+a"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let rows = rows_where(cx.state, |_| true);
        mark_rows(cx, rows)
    }
}

/// Drop every mark of the app (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectNone;

impl Command for SelectNone {
    fn id(&self) -> CommandId {
        CommandId("select:none")
    }

    fn title(&self) -> &'static str {
        "Drop every mark"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+n"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.marks.clear();
        Outcome::Handled
    }
}

/// Flip the mark of every row of the focused pane (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectInvert;

impl Command for SelectInvert {
    fn id(&self) -> CommandId {
        CommandId("select:invert")
    }

    fn title(&self) -> &'static str {
        "Invert the marks"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",v"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let rows = rows_where(cx.state, |_| true);
        if rows.is_empty() {
            return Outcome::rejected("the pane holds no entry");
        }
        for at in rows {
            cx.state.marks.toggle(at);
        }
        Outcome::Handled
    }
}

/// Mark the rows of the focused pane that match one glob (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectGlob;

impl Command for SelectGlob {
    fn id(&self) -> CommandId {
        CommandId("select:glob")
    }

    fn title(&self) -> &'static str {
        "Mark a glob"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",g"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let pattern = match cx.ask("Select pattern", "") {
            Ok(pattern) => pattern,
            Err(need) => return need,
        };
        let glob = match Glob::parse(&pattern) {
            Ok(glob) => glob,
            Err(error) => return Outcome::rejected(error.to_string()),
        };
        let rows = rows_where(cx.state, |entry| glob.matches(entry));
        mark_rows(cx, rows)
    }
}

/// Mark the rows of the focused pane with the suffix of the cursor entry
/// (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectSameExt;

impl Command for SelectSameExt {
    fn id(&self) -> CommandId {
        CommandId("select:same-ext")
    }

    fn title(&self) -> &'static str {
        "Mark the same suffix"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",x"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(wanted) = cursor_extension(cx.state) else {
            return Outcome::rejected("the cursor entry holds no suffix");
        };
        let rows = rows_where(cx.state, |entry| {
            extension_of(&entry.name_lossy()).is_some_and(|suffix| suffix == wanted)
        });
        mark_rows(cx, rows)
    }
}

/// The suffix of the cursor entry, in lower case (R-118).
fn cursor_extension(state: &AppState) -> Option<String> {
    let pane = state.active_tab().and_then(Tab::focused)?;
    extension_of(&pane.current()?.name_lossy())
}

/// The suffix of one name, in lower case (R-118).
fn extension_of(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .map(|suffix| suffix.to_string_lossy().to_lowercase())
}

/// The places of the rows between two cursor positions (R-26).
fn rows_between(pane: &Pane, start: usize, end: usize) -> Vec<Location> {
    let entries = &pane.listing.entries;
    if entries.is_empty() {
        return Vec::new();
    }
    let last = entries.len() - 1;
    let low = start.min(end).min(last);
    let high = start.max(end).min(last);
    entries[low..=high]
        .iter()
        .map(|entry| pane.at.join(&entry.name))
        .collect()
}

/// Open a range at the cursor, or mark the rows of the open range (R-26).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectVisual;

impl Command for SelectVisual {
    fn id(&self) -> CommandId {
        CommandId("select:visual")
    }

    fn title(&self) -> &'static str {
        "Range select"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["v"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let start = cx.state.visual_start;
        let (rows, cursor) = {
            let Some(pane) = cx.state.active_tab().and_then(|tab| tab.focused()) else {
                return Outcome::rejected("the pane is gone");
            };
            let rows = start.map(|start| rows_between(pane, start, pane.cursor));
            (rows, pane.cursor)
        };
        match rows {
            Some(rows) => {
                for at in rows {
                    cx.state.marks.insert(at);
                }
                cx.state.visual_start = None;
            }
            None => cx.state.visual_start = Some(cursor),
        }
        Outcome::Handled
    }
}

/// Drop every mark (R-26).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectClear;

impl Command for SelectClear {
    fn id(&self) -> CommandId {
        CommandId("select:clear")
    }

    fn title(&self) -> &'static str {
        "Clear the marks"
    }

    fn group(&self) -> Group {
        Group::Select
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+Shift+Space"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.marks.clear();
        Outcome::Handled
    }
}

/// Leave the open range and keep the marks (R-26, R-69).
#[derive(Clone, Copy, Debug, Default)]
pub struct InputCancel;

impl Command for InputCancel {
    fn id(&self) -> CommandId {
        CommandId("input:cancel")
    }

    fn title(&self) -> &'static str {
        "Cancel the input"
    }

    fn group(&self) -> Group {
        Group::App
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Esc"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.visual_start = None;
        Outcome::Handled
    }
}

/// The accepted forms of a chmod value (R-113, D-92).
const MODE_FORMS: &str = "the mode is not octal or symbolic (use 755 or u+x,go-w)";

/// The accepted forms of a chown value (R-113, D-92).
const OWNER_FORMS: &str = "the owner is not user:group, user, or :group";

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
        if text.len() > 4 {
            return None;
        }
        let mode = u32::from_str_radix(text, 8).ok()?;
        return (mode <= 0o7777).then_some(mode);
    }
    let mut out = current & 0o7777;
    for clause in text.split(',') {
        let clause = clause.trim();
        if clause.is_empty() {
            return None;
        }
        let bytes = clause.as_bytes();
        let mut index = 0usize;
        let mut shifts: Vec<u32> = Vec::new();
        while index < bytes.len() {
            match bytes[index] {
                b'u' => shifts.push(6),
                b'g' => shifts.push(3),
                b'o' => shifts.push(0),
                b'a' => {
                    shifts.extend([6, 3, 0]);
                }
                _ => break,
            }
            index += 1;
        }
        if shifts.is_empty() {
            shifts.extend([6, 3, 0]);
        }
        let &operator = bytes.get(index)?;
        if !matches!(operator, b'+' | b'-' | b'=') {
            return None;
        }
        index += 1;
        let mut perms = 0u32;
        let mut has_perm = false;
        while index < bytes.len() {
            match bytes[index] {
                b'r' => perms |= 0o4,
                b'w' => perms |= 0o2,
                b'x' => perms |= 0o1,
                _ => return None,
            }
            has_perm = true;
            index += 1;
        }
        if !has_perm && operator != b'=' {
            return None;
        }
        let mut target_mask = 0u32;
        let mut set_bits = 0u32;
        for shift in shifts {
            target_mask |= 0o7 << shift;
            set_bits |= perms << shift;
        }
        match operator {
            b'+' => out |= set_bits,
            b'-' => out &= !set_bits,
            b'=' => out = (out & !target_mask) | set_bits,
            _ => return None,
        }
    }
    Some(out)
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
    let (date, clock) = match text.split_once('T').or_else(|| text.split_once(' ')) {
        Some((date, clock)) => (date, Some(clock)),
        None => (text, None),
    };
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let (hour, minute, second) = match clock {
        None => (0i64, 0i64, 0i64),
        Some(clock) => {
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
            (hour, minute, second)
        }
    };
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) {
        return None;
    }
    let days = days_from_civil(year, month, day)?;
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?;
    if seconds >= 0 {
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds as u64))
    } else {
        Some(SystemTime::UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs()))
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
fn atime_ns(entry: &Entry) -> i128 {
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

/// Append one metadata journal record (R-137, D-115).
///
/// The call runs on a worker, so the UI thread writes no journal file. A
/// missing journal leaves the write in place with no record.
fn append_metadata(
    tasks: &TaskEngine,
    kind: JournalKind,
    items: Vec<JournalItem>,
    partial: bool,
    elevated: bool,
) -> bower_shared::Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let new = NewRecord {
        kind,
        state: bower_fs::undo::JournalState::Done,
        elevated,
        partial,
        items,
    };
    match tasks.with_journal(|journal| journal.append(new)) {
        Some(result) => result.map(|_| ()),
        None => Ok(()),
    }
}

/// Change the mode of the item list (R-113, D-92).
///
/// The default chord `,p` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileChmod;

impl Command for FileChmod {
    fn id(&self) -> CommandId {
        CommandId("file:chmod")
    }

    fn title(&self) -> &'static str {
        "Change mode"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",p"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        change_mode(cx)
    }
}

/// The storage of one metadata command (R-139).
///
/// A root-mode pane stats and writes through the elevated storage, so it can
/// act on an entry that the user cannot reach. A normal pane uses the user
/// storage.
fn metadata_storage(cx: &CmdCtx) -> Arc<dyn Storage> {
    if root_mode_pane(cx.state) {
        Arc::new(ElevatedStorage::new())
    } else {
        Arc::clone(cx.storage)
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
    let storage = metadata_storage(cx);
    let elevated = root_mode_pane(cx.state);
    let tasks = cx.tasks.clone();
    cx.tasks.submit_blocking(
        "file:chmod",
        Priority::User,
        Box::new(move || {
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
            let mut recorded = Vec::new();
            for (at, entry, new) in &planned {
                if let Err(error) = storage.set_perms(at, new.mode) {
                    append_metadata(&tasks, JournalKind::SetMode, recorded, true, elevated)?;
                    return Err(error);
                }
                if let Some(item) = metadata_item(at, entry, *new) {
                    recorded.push(item);
                }
            }
            append_metadata(&tasks, JournalKind::SetMode, recorded, false, elevated)?;
            Ok("the mode changes".to_string())
        }),
    );
    Outcome::Handled
}

/// Change the owner and group of the item list (R-113, D-92).
///
/// The default chord `,o` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileChown;

impl Command for FileChown {
    fn id(&self) -> CommandId {
        CommandId("file:chown")
    }

    fn title(&self) -> &'static str {
        "Change owner"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",o"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        change_owner(cx)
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
    let (uid, gid) = match parse_owner_spec(&value) {
        Some((uid, gid)) => (uid.map(|id| id.as_raw()), gid.map(|id| id.as_raw())),
        None => return Outcome::rejected(OWNER_FORMS),
    };
    let storage = metadata_storage(cx);
    let elevated = root_mode_pane(cx.state);
    let tasks = cx.tasks.clone();
    cx.tasks.submit_blocking(
        "file:chown",
        Priority::User,
        Box::new(move || {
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
            let mut recorded = Vec::new();
            for (at, entry, new) in &planned {
                if let Err(error) = storage.set_owner(at, new.uid, new.gid) {
                    append_metadata(&tasks, JournalKind::SetOwner, recorded, true, elevated)?;
                    return Err(error);
                }
                if let Some(item) = metadata_item(at, entry, *new) {
                    recorded.push(item);
                }
            }
            append_metadata(&tasks, JournalKind::SetOwner, recorded, false, elevated)?;
            Ok("the owner changes".to_string())
        }),
    );
    Outcome::Handled
}

/// Set both times of the item list (R-113).
///
/// The default chord `,t` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileTouch;

impl Command for FileTouch {
    fn id(&self) -> CommandId {
        CommandId("file:touch")
    }

    fn title(&self) -> &'static str {
        "Touch"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",t"]
    }

    /// An archive rejects every write (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        touch_times(cx)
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
    let storage = metadata_storage(cx);
    let elevated = root_mode_pane(cx.state);
    let tasks = cx.tasks.clone();
    cx.tasks.submit_blocking(
        "file:touch",
        Priority::User,
        Box::new(move || {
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
            let mut recorded = Vec::new();
            for (at, entry, new) in &planned {
                if let Err(error) = storage.set_times(at, Some(when), Some(when)) {
                    append_metadata(&tasks, JournalKind::SetTimes, recorded, true, elevated)?;
                    return Err(error);
                }
                if let Some(item) = metadata_item(at, entry, *new) {
                    recorded.push(item);
                }
            }
            append_metadata(&tasks, JournalKind::SetTimes, recorded, false, elevated)?;
            Ok("the times change".to_string())
        }),
    );
    Outcome::Handled
}

/// Open the properties overlay for the item list (R-114).
///
/// The default chord `Ctrl+i` lives in `keymap.toml` and in design section
/// 9.1. The state keeps the first 20 entries and the count of the rest.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileProperties;

impl Command for FileProperties {
    fn id(&self) -> CommandId {
        CommandId("file:properties")
    }

    fn title(&self) -> &'static str {
        "Properties"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+i"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let items = item_list(cx.state);
        if items.is_empty() {
            return Outcome::rejected("the pane holds no entry to act on");
        }
        let rest = items.len().saturating_sub(PROPERTIES_CAP);
        cx.state.properties = items.into_iter().take(PROPERTIES_CAP).collect();
        cx.state.properties_rest = rest;
        cx.state.properties_open = true;
        Outcome::Handled
    }
}

/// Build one plan of single locations (R-117, R-126).
fn item_plan(kind: PlanKind, sources: Vec<Location>) -> Plan {
    Plan {
        kind,
        items: sources
            .into_iter()
            .map(|at| PlanItem {
                from: at.clone(),
                to: at,
                policy: ConflictPolicy::Replace,
            })
            .collect(),
        total_bytes: None,
    }
}

/// Submit one SHA-256 task for the item list (R-117).
///
/// The default chord `,C` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileChecksum;

impl Command for FileChecksum {
    fn id(&self) -> CommandId {
        CommandId("file:checksum")
    }

    fn title(&self) -> &'static str {
        "Checksum"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",C"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let sources = item_list(cx.state);
        if sources.is_empty() {
            return Outcome::rejected("the pane holds no entry to act on");
        }
        let mut rows = Vec::with_capacity(sources.len());
        for at in &sources {
            if root_mode_pane(cx.state) && !user_can_read(cx.storage.as_ref(), at) {
                return Outcome::rejected(format!(
                    "root mode refuses a checksum of {at}, because the user cannot read it"
                ));
            }
            let entry = match cx.storage.stat(at) {
                Ok(entry) => entry,
                Err(error) => return Outcome::rejected(error.to_string()),
            };
            if entry.kind == Kind::Dir {
                return Outcome::rejected(format!(
                    "{at} is a directory, and a directory holds no checksum"
                ));
            }
            rows.push(ChecksumRow {
                at: at.clone(),
                digest: String::new(),
            });
        }
        let plan = item_plan(PlanKind::Checksum, sources);
        cx.state.checksums = rows;
        cx.tasks.submit(plan, Priority::User);
        Outcome::Handled
    }
}

/// Submit one folder-size task for the item list (R-126).
///
/// The default chord `,z` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileFolderSize;

impl Command for FileFolderSize {
    fn id(&self) -> CommandId {
        CommandId("file:folder-size")
    }

    fn title(&self) -> &'static str {
        "Folder size"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",z"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let sources = item_list(cx.state);
        if sources.is_empty() {
            return Outcome::rejected("the pane holds no entry to act on");
        }
        if root_mode_pane(cx.state) {
            for at in &sources {
                if !user_can_read(cx.storage.as_ref(), at) {
                    return Outcome::rejected(format!(
                        "root mode refuses a folder size of {at}, because the user cannot read it"
                    ));
                }
            }
        }
        for at in &sources {
            cx.state.dir_sizes.remove(at);
        }
        let plan = item_plan(PlanKind::FolderSize, sources);
        cx.tasks.submit(plan, Priority::User);
        Outcome::Handled
    }
}

/// Put one text on the system clipboard (R-119).
fn write_clipboard(text: &str, clipboard: &dyn Clipboard) -> Outcome {
    match clipboard.copy(text) {
        Ok(Some(())) => Outcome::Handled,
        Ok(None) => Outcome::rejected("the desktop holds no wl-copy program"),
        Err(error) => Outcome::rejected(error.to_string()),
    }
}

/// Copy the display path of each item, one per line (R-119).
fn copy_paths(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
    let items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let mut text = String::new();
    for item in &items {
        text.push_str(&quote_path(&item.to_string()));
        text.push('\n');
    }
    write_clipboard(&text, clipboard)
}

/// Quote one path for a POSIX shell (R-119).
///
/// A path with only safe characters stays plain. Any other path takes single
/// quotes, and a single quote inside becomes `'\''`.
fn quote_path(path: &str) -> String {
    let safe = !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+@,:%=".contains(c));
    if safe {
        return path.to_string();
    }
    let mut out = String::with_capacity(path.len() + 2);
    out.push('\'');
    for character in path.chars() {
        if character == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(character);
        }
    }
    out.push('\'');
    out
}

/// Copy the name of each item, one per line (R-119).
fn copy_names(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
    let items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    let mut text = String::new();
    for item in &items {
        let Some(name) = item.file_name() else {
            continue;
        };
        text.push_str(&name.to_string_lossy());
        text.push('\n');
    }
    if text.is_empty() {
        return Outcome::rejected("the list holds no entry with a name");
    }
    write_clipboard(&text, clipboard)
}


/// Copy the path of each item to the system clipboard (R-119).
///
/// The default chord `Ctrl+Shift+C` lives in `keymap.toml` and in design
/// section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCopyPath;

impl Command for FileCopyPath {
    fn id(&self) -> CommandId {
        CommandId("file:copy-path")
    }

    fn title(&self) -> &'static str {
        "Copy path"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+Shift+C"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        copy_paths(cx, &WaylandClipboard)
    }
}

/// Copy the name of each item to the system clipboard (R-119).
///
/// The default chord `,N` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileCopyName;

impl Command for FileCopyName {
    fn id(&self) -> CommandId {
        CommandId("file:copy-name")
    }

    fn title(&self) -> &'static str {
        "Copy name"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",N"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        copy_names(cx, &WaylandClipboard)
    }
}

/// Copy the `text/uri-list` of the item list to the clipboard (R-119).
///
/// The default chord `,L` lives in `keymap.toml` and in design section 9.1.

/// Move the pane to the target of the cursor symlink (R-120).
///
/// The default chord `,l` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneFollowLink;

impl Command for PaneFollowLink {
    fn id(&self) -> CommandId {
        CommandId("pane:follow-link")
    }

    fn title(&self) -> &'static str {
        "Follow link"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",l"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        follow_link(cx)
    }
}

/// Follow the symlink under the cursor (R-120).
fn follow_link(cx: &mut CmdCtx) -> Outcome {
    let Some((at, kind)) = cursor_entry(cx.state) else {
        return Outcome::rejected("the pane holds no entry at the cursor");
    };
    if kind != Kind::Symlink {
        return Outcome::rejected("the cursor entry is no symlink");
    }
    let entry = match cx.storage.stat(&at) {
        Ok(entry) => entry,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    let Some(link_to) = entry.link_to else {
        return Outcome::rejected("the symlink holds no target");
    };
    let target = match cx.storage.stat(&link_to) {
        Ok(_) => link_to,
        Err(error) => match relative_link_target(&at, &link_to) {
            Some(candidate) if cx.storage.stat(&candidate).is_ok() => candidate,
            _ => {
                return Outcome::rejected(format!("the symlink target is gone: {}", error.message));
            }
        },
    };
    let target_entry = match cx.storage.stat(&target) {
        Ok(entry) => entry,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    if target_entry.kind == Kind::Dir {
        return move_pane(cx, target);
    }
    let parent = target.parent().unwrap_or_else(|| target.clone());
    let outcome = move_pane(cx, parent);
    if outcome != Outcome::Handled {
        return outcome;
    }
    let Some(name) = target.file_name() else {
        return Outcome::rejected("the symlink target has no name");
    };
    let Some(pane) = focused_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    match pane
        .listing
        .entries
        .iter()
        .position(|entry| entry.name.as_os_str() == name)
    {
        Some(index) => {
            pane.cursor = index;
            Outcome::Handled
        }
        None => Outcome::rejected("the symlink target is not in its folder"),
    }
}

/// The parent-relative target of a relative symlink (R-120).
///
/// `Local::stat` joins a relative target to the link path. This call turns
/// that path into the path below the parent folder.
fn relative_link_target(link: &Location, target: &Location) -> Option<Location> {
    let rest = target.path.strip_prefix(&link.path).ok()?;
    if rest.as_os_str().is_empty() {
        return None;
    }
    let parent = link.parent()?;
    Some(parent.join(rest))
}

/// Run one executable file after a confirm row (R-127).
///
/// The default chord `,R` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileExecute;

impl Command for FileExecute {
    fn id(&self) -> CommandId {
        CommandId("file:execute")
    }

    fn title(&self) -> &'static str {
        "Execute"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",R"]
    }

    /// An archive rejects execute (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if let Some(outcome) = no_archive(cx) {
            return outcome;
        }
        execute_file(cx)
    }
}

/// Run one regular file with the execute bit (R-127).
fn execute_file(cx: &mut CmdCtx) -> Outcome {
    if root_mode_pane(cx.state) {
        return Outcome::rejected("root mode refuses execute");
    }
    let items = item_list(cx.state);
    if items.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    if items.len() != 1 {
        return Outcome::rejected("execute runs one file at a time");
    }
    let at = &items[0];
    let entry = match cx.storage.stat(at) {
        Ok(entry) => entry,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    if entry.kind != Kind::File {
        return Outcome::rejected("execute runs a regular file only");
    }
    let Some(perms) = entry.perms else {
        return Outcome::rejected("the file has no execute bit");
    };
    if perms.mode & 0o111 == 0 {
        return Outcome::rejected("the file has no execute bit");
    }
    let answer = match cx.confirm("Execute this file? [Y/n]", true) {
        Ok(answer) => answer,
        Err(need) => return need,
    };
    if !answer {
        return Outcome::Handled;
    }
    let cwd = at.parent().unwrap_or_else(|| at.clone()).path;
    cx.state.open_request = Some(ProcessSpec {
        program: at.path.to_string_lossy().into_owned(),
        args: Vec::new(),
        cwd,
        mode: SpawnMode::Detached,
        temp_path: None,
    });
    Outcome::Handled
}

/// The location that a device command acts on (R-116).
///
/// A focused sidebar row gives its place. Another focus gives the first item
/// of the item list.
fn device_target(cx: &CmdCtx) -> std::result::Result<Location, Outcome> {
    if cx.state.focus == FocusId::Sidebar {
        return cx
            .state
            .sidebar
            .current()
            .map(|place| place.at.clone())
            .ok_or_else(|| Outcome::rejected("the sidebar holds no row"));
    }
    item_list(cx.state)
        .into_iter()
        .next()
        .ok_or_else(|| Outcome::rejected("the pane holds no entry to act on"))
}

/// Mount the file system of the mount row or mount point (R-116).
///
/// The default chord `,M` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceMount;

impl Command for DeviceMount {
    fn id(&self) -> CommandId {
        CommandId("device:mount")
    }

    fn title(&self) -> &'static str {
        "Mount"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",M"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let at = match device_target(cx) {
            Ok(at) => at,
            Err(outcome) => return outcome,
        };
        cx.tasks.submit_blocking(
            "device:mount",
            Priority::User,
            Box::new(move || {
                bower_fs::device::mount(&at)?;
                Ok("the file system mounts".to_string())
            }),
        );
        Outcome::Handled
    }
}

/// Unmount the file system of the mount row or mount point (R-116).
///
/// The default chord `,U` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceUnmount;

impl Command for DeviceUnmount {
    fn id(&self) -> CommandId {
        CommandId("device:unmount")
    }

    fn title(&self) -> &'static str {
        "Unmount"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",U"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let at = match device_target(cx) {
            Ok(at) => at,
            Err(outcome) => return outcome,
        };
        cx.tasks.submit_blocking(
            "device:unmount",
            Priority::User,
            Box::new(move || {
                bower_fs::device::unmount(&at)?;
                Ok("the file system unmounts".to_string())
            }),
        );
        Outcome::Handled
    }
}

/// Eject the drive of the mount row or mount point (R-116).
///
/// The default chord `,X` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceEject;

impl Command for DeviceEject {
    fn id(&self) -> CommandId {
        CommandId("device:eject")
    }

    fn title(&self) -> &'static str {
        "Eject"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",X"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let at = match device_target(cx) {
            Ok(at) => at,
            Err(outcome) => return outcome,
        };
        cx.tasks.submit_blocking(
            "device:eject",
            Priority::User,
            Box::new(move || {
                bower_fs::device::eject(&at)?;
                Ok("the drive ejects".to_string())
            }),
        );
        Outcome::Handled
    }
}

/// The trash commands that wave 4 ships (R-115, R-130).
///
/// The list stays apart from `file_commands`, so the wave 4 list keeps its
/// size.
pub fn trash_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(TrashBrowse),
        Box::new(TrashRestore),
        Box::new(TrashEmpty),
    ]
}

/// The metadata and operation commands that wave 6 ships (R-113 to R-127).
///
/// The list stays apart from `file_commands`, so each earlier list keeps its
/// size. The catalog holds the chords of these ids (D-29).
pub fn metadata_commands() -> Vec<Box<dyn Command>> {
    vec![
        Box::new(FileChmod),
        Box::new(FileChown),
        Box::new(FileTouch),
        Box::new(FileProperties),
        Box::new(FileChecksum),
        Box::new(FileFolderSize),
        Box::new(FileCopyPath),
        Box::new(FileCopyName),
        Box::new(PaneFollowLink),
        Box::new(FileExecute),
        Box::new(DeviceMount),
        Box::new(DeviceUnmount),
        Box::new(DeviceEject),
    ]
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use bower_fs::undo::{
        Journal, JournalItem, JournalKind, JournalState, NewRecord, SchemeTag, WireLocation,
    };
    use bower_fs::{BoxReader, Local, Mount, Progress, Storage, WatchSink, WatcherHandle};
    use bower_shared::{Entry, IconId, Listing, Location, PaneId, Result, TabId};

    use crate::Answer;

    use super::*;
    use crate::FocusId;
    use crate::layout::{Axis, Node, Pane, Tab};
    use crate::notifier::Notifier;
    use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
    use crate::state::{AppState, Place, PlaceKind};
    use crate::task::{Priority, TaskEngine, TaskView};

    /// The size of the test file.
    const MIB: u64 = 1024 * 1024;

    /// The timeout of one test wait.
    const TIMEOUT: Duration = Duration::from_secs(30);

    fn state() -> AppState {
        let at = Location::new_local("/tmp");
        let pane = Pane::new(PaneId(1), Listing::empty(at, 0));
        AppState::new(Tab::new(TabId(1), pane))
    }

    /// One plan with one copy from `dir/from` to `dir/to`.
    fn one_copy(dir: &Path, from: &str, to: &str) -> Plan {
        Plan {
            kind: PlanKind::Copy,
            items: vec![PlanItem {
                from: Location::new_local(dir.join(from)),
                to: Location::new_local(dir.join(to)),
                policy: ConflictPolicy::Replace,
            }],
            total_bytes: None,
        }
    }

    /// One backend that holds each copy until the test releases it.
    ///
    /// The holder makes the cancel test free of a timing race.
    struct GateStorage {
        inner: Local,
        entered: Mutex<bool>,
        entered_wake: Condvar,
        release: Mutex<bool>,
        release_wake: Condvar,
    }

    impl GateStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
                entered: Mutex::new(false),
                entered_wake: Condvar::new(),
                release: Mutex::new(false),
                release_wake: Condvar::new(),
            }
        }

        /// Wait until a worker starts the first copy.
        fn wait_entered(&self) {
            let mut entered = self.entered.lock().expect("the entered lock");
            while !*entered {
                entered = self.entered_wake.wait(entered).expect("the entered wait");
            }
        }

        /// Let the held copy continue.
        fn release(&self) {
            let mut release = self.release.lock().expect("the release lock");
            *release = true;
            self.release_wake.notify_all();
        }
    }

    impl Storage for GateStorage {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            self.inner.read_dir(at)
        }

        fn stat(&self, at: &Location) -> Result<Entry> {
            self.inner.stat(at)
        }

        fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
            self.inner.read_prefix(at, max)
        }

        fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
            self.inner.read(at, range)
        }

        fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
            self.inner.write(at, data)
        }

        fn create_dir(&self, at: &Location) -> Result<()> {
            self.inner.create_dir(at)
        }

        fn create_file(&self, at: &Location) -> Result<()> {
            self.inner.create_file(at)
        }

        fn remove(&self, at: &Location) -> Result<()> {
            self.inner.remove(at)
        }

        fn trash(&self, at: &Location) -> Result<()> {
            self.inner.trash(at)
        }

        fn rename(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.rename(from, to)
        }

        fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()> {
            {
                let mut entered = self.entered.lock().expect("the entered lock");
                *entered = true;
                self.entered_wake.notify_all();
            }
            let mut release = self.release.lock().expect("the release lock");
            while !*release {
                release = self.release_wake.wait(release).expect("the release wait");
            }
            drop(release);
            self.inner.copy(from, to, watch)
        }

        fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
            self.inner.symlink(target, at)
        }

        fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.hard_link(from, to)
        }

        fn free_space(&self, at: &Location) -> Result<Option<u64>> {
            self.inner.free_space(at)
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            self.inner.mounts()
        }

        fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
            self.inner.watch(at, sink)
        }
    }

    #[test]
    fn the_task_commands_hold_their_ids_and_groups() {
        let commands = task_commands();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].id().as_str(), "task:list");
        assert_eq!(commands[0].title(), "Task list");
        assert_eq!(commands[0].group(), Group::App);
        assert_eq!(commands[1].id().as_str(), "task:cancel");
        assert_eq!(commands[1].title(), "Cancel a task");
        assert_eq!(commands[1].group(), Group::App);
        assert!(!commands[1].default_keys().is_empty());
    }

    #[test]
    fn the_task_list_flips_the_open_flag_twice() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert!(!state.tasks_open);
        for open in [true, false] {
            let notify = Notifier::new();
            let preview_rules = preview::PreviewRules::default();
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                notify: &notify,
                tasks: &tasks,
                target: FocusId::Sidebar,
                shell_template: "",
                terminal_template: "",
                opener_rules: &[],
                preview: &preview_rules,
                answer: None,
            };
            assert_eq!(TaskList.run(&mut cx), Outcome::Handled);
            assert_eq!(state.tasks_open, open);
        }
    }

    #[test]
    fn a_cancel_on_an_empty_engine_is_rejected() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target: FocusId::Sidebar,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(
            TaskCancel.run(&mut cx),
            Outcome::rejected("the task list holds no task at the cursor")
        );
    }

    #[test]
    fn a_cancel_on_a_running_task_cancels_it() {
        let dir = tempfile::tempdir().expect("the test directory");
        let gate = Arc::new(GateStorage::new());
        let storage: Arc<dyn Storage> = gate.clone();
        storage
            .write(
                &Location::new_local(dir.path().join("source.bin")),
                &vec![7u8; MIB as usize],
            )
            .expect("write the test source");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        // A first copy holds the only worker, so the target task waits.
        let blocker = tasks.submit(
            one_copy(dir.path(), "source.bin", "blocker.bin"),
            Priority::User,
        );
        gate.wait_entered();
        let id = tasks.submit(
            one_copy(dir.path(), "source.bin", "target.bin"),
            Priority::User,
        );
        assert!(blocker < id);
        let mut state = state();
        state.task_cursor = 1;
        {
            let notify = Notifier::new();
            let preview_rules = preview::PreviewRules::default();
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                notify: &notify,
                tasks: &tasks,
                target: FocusId::Sidebar,
                shell_template: "",
                terminal_template: "",
                opener_rules: &[],
                preview: &preview_rules,
                answer: None,
            };
            assert_eq!(TaskCancel.run(&mut cx), Outcome::Handled);
        }
        gate.release();
        let view = tasks.wait(id, TIMEOUT).expect("the target task ends");
        assert_eq!(view.state, TaskState::Cancelled);
    }

    /// One listing of `names` in the directory `at`.
    fn listing_of(at: &Path, names: &[&str]) -> Listing {
        Listing {
            at: Location::new_local(at),
            entries: Arc::from(
                names
                    .iter()
                    .map(|name| Entry::file(*name))
                    .collect::<Vec<Entry>>(),
            ),
            generation: 1,
            readable: true,
            truncated: false,
        }
    }

    /// One state with one pane at `at` and one listing of `names`.
    fn pane_state(at: &Path, names: &[&str]) -> AppState {
        let pane = Pane::new(PaneId(1), listing_of(at, names));
        AppState::new(Tab::new(TabId(1), pane))
    }

    /// Move one pane to `at` and give it an empty listing there.
    fn place_pane(tab: &mut Tab, id: PaneId, at: &Path) {
        let pane = tab.panes.get_mut(&id).expect("the tab holds the pane");
        pane.at = Location::new_local(at);
        pane.listing = Listing::empty(pane.at.clone(), 1);
        pane.cursor = 0;
    }

    /// Write one file of `size` bytes and give its location.
    fn write_file(storage: &dyn Storage, dir: &Path, name: &str, size: usize) -> Location {
        let at = Location::new_local(dir.join(name));
        storage
            .write(&at, &vec![3u8; size])
            .expect("write the test file");
        at
    }

    /// Run one command over `state` and give the outcome.
    fn run_command(
        command: &dyn Command,
        state: &mut AppState,
        storage: &Arc<dyn Storage>,
        tasks: &TaskEngine,
    ) -> Outcome {
        let target = state.focus;
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state,
            storage,
            tasks,
            notify: &notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        command.run(&mut cx)
    }

    /// Run one command with the opener rules of the test and give the outcome.
    fn run_with_rules(
        command: &dyn Command,
        state: &mut AppState,
        storage: &Arc<dyn Storage>,
        tasks: &TaskEngine,
        rules: &[OpenerRule],
    ) -> Outcome {
        let target = state.focus;
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state,
            storage,
            tasks,
            notify: &notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: rules,
            preview: &preview_rules,
            answer: None,
        };
        command.run(&mut cx)
    }

    /// The text of one open request, with the arguments joined by a space.
    fn open_text(state: &AppState) -> String {
        state
            .open_request
            .as_ref()
            .expect("the run asks for an open request")
            .args
            .join(" ")
    }

    /// Run one yank or cut step and one paste step over two marks, and give
    /// the mark count after the paste.
    fn marks_after_one_run(cut: bool) -> usize {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
        state
            .marks
            .insert(write_file(&*storage, sources.path(), "a.txt", 3));
        state
            .marks
            .insert(write_file(&*storage, sources.path(), "b.txt", 5));
        let clipboard = StubClipboard::default();
        assert_eq!(
            run_clipboard(
                |cx, clip| fill_register(cx, cut, clip),
                &mut state,
                &storage,
                &tasks,
                &clipboard
            )
            .0,
            Outcome::Handled
        );
        assert_eq!(
            run_clipboard(
                |cx, clip| paste(cx, clip),
                &mut state,
                &storage,
                &tasks,
                &clipboard
            )
            .0,
            Outcome::Handled
        );
        let id = tasks.snapshot()[0].id;
        tasks.wait(id, TIMEOUT).expect("the task ends");
        state.marks.len()
    }

    /// One clipboard stub with a fixed text and no child process (R-111).
    #[derive(Default)]
    struct StubClipboard {
        text: Option<String>,
        written: Mutex<Vec<String>>,
    }

    impl StubClipboard {
        /// One clipboard that answers `text`.
        fn with_text(text: &str) -> Self {
            Self {
                text: Some(text.to_string()),
                written: Mutex::new(Vec::new()),
            }
        }

        /// The texts that the test wrote, in call order.
        fn written(&self) -> Vec<String> {
            self.written.lock().expect("the written lock").clone()
        }
    }

    impl Clipboard for StubClipboard {
        fn copy(&self, text: &str) -> Result<Option<()>> {
            self.written
                .lock()
                .expect("the written lock")
                .push(text.to_string());
            Ok(Some(()))
        }

        fn paste(&self) -> Result<Option<String>> {
            Ok(self.text.clone())
        }
    }

    /// Run one file step with a stub clipboard and give the outcome and the
    /// notices of the run.
    fn run_clipboard(
        step: impl FnOnce(&mut CmdCtx, &dyn Clipboard) -> Outcome,
        state: &mut AppState,
        storage: &Arc<dyn Storage>,
        tasks: &TaskEngine,
        clipboard: &dyn Clipboard,
    ) -> (Outcome, Vec<Notice>) {
        let target = state.focus;
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state,
            storage,
            tasks,
            notify: &notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        let outcome = step(&mut cx, clipboard);
        (outcome, notify.snapshot())
    }

    /// One engine with the undo journal of a temp state home (R-128).
    fn engine_with_journal(storage: &Arc<dyn Storage>, home: &Path) -> TaskEngine {
        let journal = Journal::load(Some(home.to_path_buf())).expect("the journal");
        TaskEngine::new(1, Arc::clone(storage)).attach_journal(journal)
    }

    /// Wait for the newest task and assert that it ends `Done` (N-16).
    fn wait_last_done(tasks: &TaskEngine) -> TaskView {
        let views = tasks.snapshot();
        let id = views.last().expect("one task").id;
        let view = tasks.wait(id, TIMEOUT).expect("the task ends");
        assert_eq!(view.state, TaskState::Done);
        view
    }

    /// The journal form of one local location (D-117).
    fn wire(at: &Location) -> WireLocation {
        WireLocation {
            scheme: SchemeTag::Local,
            container: None,
            path: at.path.as_os_str().as_bytes().to_vec(),
        }
    }

    /// One journal item with the given size and mtime.
    fn wire_item(from: &Location, to: Option<&Location>, size: u64, at: i128) -> JournalItem {
        JournalItem {
            from: wire(from),
            to: to.map(wire),
            backup: None,
            size,
            mtime_ns: at,
            inode: 0,
            old: None,
            new: None,
        }
    }

    /// The fingerprint of one location as the journal keeps it (D-99).
    fn fingerprint(storage: &dyn Storage, at: &Location) -> (u64, i128) {
        let entry = storage.stat(at).expect("the test stat");
        let mtime = entry
            .modified
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_nanos() as i128)
            .unwrap_or(0);
        (entry.size, mtime)
    }

    /// One state over an empty pane at `dir`.
    fn empty_state(dir: &Path) -> AppState {
        let at = Location::new_local(dir);
        AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(at, 0)),
        ))
    }

    /// One storage that records each copy pair and each trash call, then
    /// passes the call to `Local`.
    struct RecordStorage {
        inner: Local,
        copies: Mutex<Vec<(Location, Location)>>,
        removes: Mutex<Vec<Location>>,
        restores: Mutex<Vec<Vec<Location>>>,
        restore_error: Mutex<Option<String>>,
        empties: Mutex<usize>,
        read_dir_override: Mutex<Option<Result<Listing>>>,
    }

    impl RecordStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
                copies: Mutex::new(Vec::new()),
                removes: Mutex::new(Vec::new()),
                restores: Mutex::new(Vec::new()),
                restore_error: Mutex::new(None),
                empties: Mutex::new(0),
                read_dir_override: Mutex::new(None),
            }
        }

        /// The copy pairs that the storage holds, in call order.
        fn copies(&self) -> Vec<(Location, Location)> {
            self.copies.lock().expect("the copies lock").clone()
        }

        /// The remove calls that the storage holds, in call order.
        fn removes(&self) -> Vec<Location> {
            self.removes.lock().expect("the removes lock").clone()
        }

        /// The trash restore calls that the storage holds, in call order.
        fn restores(&self) -> Vec<Vec<Location>> {
            self.restores.lock().expect("the restores lock").clone()
        }

        /// Make each later trash restore fail with `message`.
        fn fail_restores(&self, message: &str) {
            *self.restore_error.lock().expect("the restore error lock") = Some(message.to_string());
        }

        /// The number of trash empty calls.
        fn empties(&self) -> usize {
            *self.empties.lock().expect("the empties lock")
        }

        /// Make each later directory read fail with `NotFound`.
        fn missing_read_dir(&self, at: &Location) {
            *self.read_dir_override.lock().expect("the read dir lock") = Some(Err(BowerError::at(
                ErrorKind::NotFound,
                "no folder",
                at.clone(),
            )));
        }

        /// Make each later directory read return an empty listing.
        fn empty_read_dir(&self, at: &Location) {
            *self.read_dir_override.lock().expect("the read dir lock") =
                Some(Ok(Listing::empty(at.clone(), 0)));
        }
    }

    impl Storage for RecordStorage {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            if let Some(result) = self
                .read_dir_override
                .lock()
                .expect("the read dir lock")
                .clone()
            {
                return result;
            }
            self.inner.read_dir(at)
        }

        fn stat(&self, at: &Location) -> Result<Entry> {
            self.inner.stat(at)
        }

        fn read_prefix(&self, at: &Location, max: u64) -> Result<Vec<u8>> {
            self.inner.read_prefix(at, max)
        }

        fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
            self.inner.read(at, range)
        }

        fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
            self.inner.write(at, data)
        }

        fn create_dir(&self, at: &Location) -> Result<()> {
            self.inner.create_dir(at)
        }

        fn create_file(&self, at: &Location) -> Result<()> {
            self.inner.create_file(at)
        }

        fn remove(&self, at: &Location) -> Result<()> {
            self.removes
                .lock()
                .expect("the removes lock")
                .push(at.clone());
            self.inner.remove(at)
        }

        fn trash(&self, at: &Location) -> Result<()> {
            self.inner.trash(at)
        }

        fn rename(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.rename(from, to)
        }

        fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()> {
            self.copies
                .lock()
                .expect("the copies lock")
                .push((from.clone(), to.clone()));
            self.inner.copy(from, to, watch)
        }

        fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
            self.inner.symlink(target, at)
        }

        fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.hard_link(from, to)
        }

        fn free_space(&self, at: &Location) -> Result<Option<u64>> {
            self.inner.free_space(at)
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            self.inner.mounts()
        }

        fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
            self.inner.watch(at, sink)
        }

        fn restore_trash(&self, items: &[Location]) -> Result<usize> {
            self.restores
                .lock()
                .expect("the restores lock")
                .push(items.to_vec());
            if let Some(message) = self
                .restore_error
                .lock()
                .expect("the restore error lock")
                .clone()
            {
                let at = items
                    .first()
                    .cloned()
                    .unwrap_or_else(|| Location::new_local("/tmp"));
                return Err(BowerError::at(ErrorKind::NotFound, message, at));
            }
            Ok(items.len())
        }

        fn empty_trash(&self) -> Result<usize> {
            *self.empties.lock().expect("the empties lock") += 1;
            Ok(2)
        }
    }

    #[test]
    fn the_file_commands_hold_their_ids_and_groups() {
        let commands = file_commands();
        let rows = [
            ("file:yank", "Yank"),
            ("file:cut", "Cut"),
            ("file:paste", "Paste"),
            ("clipboard:clear", "Clear the clipboard"),
            ("file:duplicate", "Duplicate"),
            ("file:trash", "Move to trash"),
            ("file:rename", "Rename"),
            ("paste:copy", "Copy to the other pane"),
            ("paste:move", "Move to the other pane"),
            ("file:undo", "Undo"),
            ("file:redo", "Redo"),
            ("undo:history", "Undo history"),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), Group::File);
            assert!(!command.default_keys().is_empty());
        }
    }

    #[test]
    fn a_yank_fills_the_register_from_the_cursor_entry() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &["a.txt", "b.txt"]);
        let clipboard = StubClipboard::default();
        let source = Location::new_local(dir.path().join("a.txt"));

        let (outcome, _) = run_clipboard(
            |cx, clip| fill_register(cx, false, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        assert_eq!(state.register.items, vec![source.clone()]);
        assert!(!state.register.cut);
        assert_eq!(clipboard.written(), vec![uri_list(&[source])]);
    }

    #[test]
    fn a_two_mark_yank_and_paste_build_two_items_and_keep_the_marks() {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
        let first = write_file(&*storage, sources.path(), "a.txt", 3);
        let second = write_file(&*storage, sources.path(), "b.txt", 5);
        state.marks.insert(first.clone());
        state.marks.insert(second.clone());
        let clipboard = StubClipboard::default();

        let (outcome, _) = run_clipboard(
            |cx, clip| fill_register(cx, false, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        assert_eq!(state.register.items, vec![first.clone(), second.clone()]);
        assert_eq!(clipboard.written(), vec![uri_list(&[first, second])]);

        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Copy);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.total, Some(8));
        assert!(
            storage
                .stat(&Location::new_local(target.path().join("a.txt")))
                .is_ok()
        );
        assert!(
            storage
                .stat(&Location::new_local(target.path().join("b.txt")))
                .is_ok()
        );
        let copies = record.copies();
        assert_eq!(copies.len(), 2);
        assert_eq!(
            copies[0].1,
            Location::new_local(target.path().join("a.txt"))
        );
        assert_eq!(state.marks.len(), 2);
        assert_eq!(state.register.items.len(), 2);
    }

    #[test]
    fn a_two_mark_trash_builds_two_items_and_removes_the_marks() {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
        state
            .marks
            .insert(write_file(&*storage, sources.path(), "a.txt", 3));
        state
            .marks
            .insert(write_file(&*storage, sources.path(), "b.txt", 5));
        assert_eq!(
            run_answered_on(
                &FileTrash,
                &mut state,
                &storage,
                &tasks,
                "Move 2 items to the trash? [y/N]",
                "yes",
            ),
            Outcome::Handled
        );
        assert!(state.marks.is_empty());
        let id = tasks.snapshot()[0].id;
        let view = tasks.wait(id, TIMEOUT).expect("the trash task ends");
        assert_eq!(view.total, Some(8));
    }

    #[test]
    fn a_rename_asks_for_a_new_name_and_moves_the_entry() {
        let dir = tempfile::tempdir().expect("the directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let file = write_file(&*storage, dir.path(), "old.txt", 3);
        let mut state = pane_state(dir.path(), &["old.txt"]);
        let prompt = "Rename old.txt to:";
        assert_eq!(
            run_command(&FileRename, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::with_initial(prompt, "old.txt"))
        );
        assert_eq!(
            run_answered_on(&FileRename, &mut state, &storage, &tasks, prompt, "new.txt"),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        let view = tasks.wait(views[0].id, TIMEOUT).expect("the rename ends");
        assert_eq!(view.state, TaskState::Done);
        let moved = Location::new_local(dir.path().join("new.txt"));
        assert!(storage.stat(&moved).is_ok(), "the new name exists");
        assert!(storage.stat(&file).is_err(), "the old name left");
        assert_eq!(
            run_answered_on(&FileRename, &mut state, &storage, &tasks, prompt, "bad/name"),
            Outcome::Rejected("the new name must be one path part".to_string())
        );
    }

    #[test]
    fn a_multi_rename_asks_once_and_numbers_the_names() {
        let dir = tempfile::tempdir().expect("the directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let first = write_file(&*storage, dir.path(), "a.txt", 1);
        let second = write_file(&*storage, dir.path(), "b.txt", 2);
        let mut state = pane_state(dir.path(), &["a.txt", "b.txt"]);
        state.marks.insert(first.clone());
        state.marks.insert(second.clone());
        let prompt = "Rename 2 items to:";
        assert_eq!(
            run_command(&FileRename, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::with_initial(prompt, "a.txt"))
        );
        assert_eq!(
            run_answered_on(&FileRename, &mut state, &storage, &tasks, prompt, "note.txt"),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        let view = tasks.wait(views[0].id, TIMEOUT).expect("the rename ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(storage.stat(&Location::new_local(dir.path().join("note (1).txt"))).is_ok());
        assert!(storage.stat(&Location::new_local(dir.path().join("note (2).txt"))).is_ok());
        assert!(storage.stat(&first).is_err());
        assert!(storage.stat(&second).is_err());
    }

    #[test]
    fn a_trash_asks_one_confirm_and_no_cancels() {
        let dir = tempfile::tempdir().expect("the directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let file = write_file(&*storage, dir.path(), "notes.txt", 4);
        let mut state = pane_state(dir.path(), &["notes.txt"]);
        state.marks.insert(file.clone());
        let prompt = "Move 1 item to the trash? [y/N]";
        assert_eq!(
            run_command(&FileTrash, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::confirm(prompt, false))
        );
        assert!(tasks.snapshot().is_empty(), "the confirm starts no task");
        assert_eq!(
            run_answered_on(&FileTrash, &mut state, &storage, &tasks, prompt, "no"),
            Outcome::Handled
        );
        assert!(tasks.snapshot().is_empty(), "no cancels the delete");
        assert_eq!(
            run_answered_on(&FileTrash, &mut state, &storage, &tasks, prompt, "yes"),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Trash);
    }

    #[test]
    fn a_trash_clears_no_register() {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
        let first = write_file(&*storage, sources.path(), "a.txt", 3);
        let second = write_file(&*storage, sources.path(), "b.txt", 5);
        state.marks.insert(first.clone());
        state.marks.insert(second.clone());
        let clipboard = StubClipboard::default();
        let (outcome, _) = run_clipboard(
            |cx, clip| fill_register(cx, false, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);

        assert_eq!(
            run_answered_on(
                &FileTrash,
                &mut state,
                &storage,
                &tasks,
                "Move 2 items to the trash? [y/N]",
                "yes",
            ),
            Outcome::Handled
        );
        assert_eq!(state.register.items, vec![first, second]);
        assert!(!state.register.cut);
    }

    #[test]
    fn a_cut_paste_builds_a_move_and_clears_the_register_after_done() {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &["a.txt", "b.txt"]);
        let first = write_file(&*storage, sources.path(), "a.txt", 3);
        state.marks.insert(first.clone());
        let clipboard = StubClipboard::default();

        let (outcome, _) = run_clipboard(
            |cx, clip| fill_register(cx, true, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        assert!(state.register.cut);

        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Move);
        assert_eq!(state.paste_task, Some(views[0].id));

        let running = [TaskView {
            id: views[0].id,
            kind: PlanKind::Move,
            done: 0,
            total: None,
            state: TaskState::Running,
        }];
        assert!(!state.finish_paste(&running));
        assert_eq!(state.register.items, vec![first]);

        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the move task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(state.finish_paste(&tasks.snapshot()));
        assert!(state.register.is_empty());
        assert!(!state.register.cut);
        assert_eq!(state.paste_task, None);
    }

    #[test]
    fn a_paste_with_an_empty_register_reads_the_system_clipboard() {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &[]);
        let source = write_file(&*storage, sources.path(), "a.txt", 3);
        let text = format!(
            "https://example.com/a\n{}",
            uri_list(std::slice::from_ref(&source))
        );
        let clipboard = StubClipboard::with_text(&text);

        let (outcome, notices) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].text.contains("not local"));
        assert!(state.register.is_empty());
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Copy);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            storage
                .stat(&Location::new_local(target.path().join("a.txt")))
                .is_ok()
        );
    }

    #[test]
    fn a_paste_with_an_empty_register_and_no_program_is_rejected() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &[]);
        let clipboard = StubClipboard::default();

        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        let Outcome::Rejected(reason) = outcome else {
            panic!("the paste gives no rejection");
        };
        assert!(reason.contains("wl-paste"));
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn a_duplicate_copies_beside_the_source() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        write_file(&*storage, dir.path(), "notes.txt", 3);
        let mut state = local_state(dir.path(), &storage);
        put_cursor_on(&mut state, "notes.txt");

        assert_eq!(
            run_command(&FileDuplicate, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let id = tasks.snapshot()[0].id;
        let view = tasks.wait(id, TIMEOUT).expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            storage
                .stat(&Location::new_local(dir.path().join("notes (1).txt")))
                .is_ok()
        );
        assert!(
            storage
                .stat(&Location::new_local(dir.path().join("notes.txt")))
                .is_ok()
        );
    }

    #[test]
    fn a_duplicate_is_hidden_and_rejected_inside_an_archive() {
        let mut state = state();
        state
            .active_tab_mut()
            .expect("the active tab")
            .focused_mut()
            .expect("the focused pane")
            .at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/"),
        );
        let command = FileDuplicate;
        assert!(!command.archive_ok());
        assert!(!command.available(&crate::command::PaletteContext { in_archive: true }));
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&command, &mut state, &storage, &tasks),
            Outcome::rejected("not supported inside an archive")
        );
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn a_name_that_the_target_holds_asks_for_the_whole_plan() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        write_file(&*storage, dir.path(), "a.txt", 3);
        let mut state = pane_state(dir.path(), &["a.txt", "b.txt"]);
        let clipboard = StubClipboard::default();
        let (outcome, _) = run_clipboard(
            |cx, clip| fill_register(cx, true, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);

        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(
            outcome,
            Outcome::NeedsInput(InputSpec::with_initial(
                "The target holds an entry with this name",
                "replace"
            ))
        );
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn a_copy_paste_done_clears_the_register() {
        let source = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(target.path(), &[]);
        let from = write_file(&*storage, source.path(), "a.txt", 3);
        state.register.set_yank(vec![from]);
        let clipboard = StubClipboard::default();
        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        let view = tasks.wait(views[0].id, TIMEOUT).expect("the copy task ends");
        assert!(state.finish_paste(&[view]));
        assert!(state.register.is_empty(), "a copy paste clears the register");
    }

    #[test]
    fn a_copy_paste_of_a_held_name_keeps_both_files() {
        let source = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let notes = Location::new_local(source.path().join("notes.txt"));
        storage.write(&notes, b"first").expect("write the source");
        let mut state = local_state(target.path(), &storage);
        state.register.set_yank(vec![notes.clone()]);
        let clipboard = StubClipboard::default();

        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        wait_last_done(&tasks);

        storage.write(&notes, b"second").expect("change the source");
        let (outcome, _) = run_clipboard(
            |cx, clip| paste(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        wait_last_done(&tasks);

        let first = Location::new_local(target.path().join("notes.txt"));
        let second = Location::new_local(target.path().join("notes (1).txt"));
        assert_eq!(
            storage.read_prefix(&first, 16).expect("the first file"),
            b"first"
        );
        assert_eq!(
            storage.read_prefix(&second, 16).expect("the kept copy"),
            b"second"
        );
    }

    #[test]
    fn a_paste_copy_targets_the_other_pane() {
        let sources = tempfile::tempdir().expect("the source directory");
        let target = tempfile::tempdir().expect("the target directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let pane = Pane::new(PaneId(1), listing_of(sources.path(), &["a.txt", "b.txt"]));
        let mut tab = Tab::new(TabId(1), pane);
        let other = tab.split(Axis::Horizontal, 0.5).expect("the tab splits");
        place_pane(&mut tab, other, target.path());
        let mut state = AppState::new(tab);
        write_file(&*storage, sources.path(), "a.txt", 3);
        assert_eq!(
            run_command(&PasteCopy, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let id = tasks.snapshot()[0].id;
        let view = tasks.wait(id, TIMEOUT).expect("the copy task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            storage
                .stat(&Location::new_local(target.path().join("a.txt")))
                .is_ok()
        );
    }

    #[test]
    fn an_undo_of_a_trash_record_restores_the_items() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let tasks = engine_with_journal(&storage, home.path());
        let at = Location::new_local(dir.path().join("gone.txt"));
        tasks
            .with_journal(|journal| {
                journal.append(NewRecord::done(
                    JournalKind::Trash,
                    vec![wire_item(&at, None, 0, 0)],
                ))
            })
            .expect("the engine holds a journal")
            .expect("the record");
        let mut state = empty_state(dir.path());

        assert_eq!(
            run_command(&FileUndo, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        // The restore runs on a task, so the test waits for its end (R-128).
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        let view = tasks.wait(views[0].id, TIMEOUT).expect("the restore ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(record.restores(), vec![vec![at]]);
        let records = tasks.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].state, JournalState::Undone);
        assert_eq!(state.undo.redos, vec![records[0].id]);
    }

    #[test]
    fn a_redo_after_an_undo_applies_the_operation_again() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = engine_with_journal(&storage, home.path());
        let from = write_file(&*storage, dir.path(), "a.txt", 4);
        let to = write_file(&*storage, dir.path(), "b.txt", 4);
        let (size, at) = fingerprint(&*storage, &to);
        tasks
            .with_journal(|journal| {
                journal.append(NewRecord::done(
                    JournalKind::Move,
                    vec![wire_item(&from, Some(&to), size, at)],
                ))
            })
            .expect("the engine holds a journal")
            .expect("the record");
        let mut state = empty_state(dir.path());

        assert_eq!(
            run_command(&FileUndo, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let first = tasks.snapshot()[0].id;
        let view = tasks.wait(first, TIMEOUT).expect("the undo task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            storage.stat(&from).is_ok(),
            "the undo moved the target back"
        );
        let records = tasks.journal_records().expect("the journal records");
        assert_eq!(records[0].state, JournalState::Undone);

        assert_eq!(
            run_command(&FileRedo, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 2);
        assert_eq!(views[1].kind, PlanKind::Move);
        let view = tasks
            .wait(views[1].id, TIMEOUT)
            .expect("the redo task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(storage.stat(&to).is_ok(), "the redo moved the target again");
        let records = tasks.journal_records().expect("the journal records");
        assert_eq!(records[0].state, JournalState::Done);
        assert!(state.undo.redos.is_empty());
    }

    /// Run one Create-record undo with the given storage pair (R-128).
    ///
    /// The result is the remove call list of the base storage and the elevated
    /// storage.
    fn run_elevated_create_undo(elevated: bool) -> (Vec<Location>, Vec<Location>) {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let base = Arc::new(RecordStorage::new());
        let base_dyn: Arc<dyn Storage> = base.clone();
        let elevated_storage = Arc::new(RecordStorage::new());
        let elevated_dyn: Arc<dyn Storage> = elevated_storage.clone();
        let tasks = engine_with_journal(&base_dyn, home.path());
        let at = write_file(&*base, dir.path(), "made.txt", 3);
        let (size, time) = fingerprint(&*base, &at);
        tasks
            .with_journal(|journal| {
                let mut new =
                    NewRecord::done(JournalKind::Create, vec![wire_item(&at, None, size, time)]);
                new.elevated = elevated;
                journal.append(new)
            })
            .expect("the engine holds a journal")
            .expect("the record");
        let mut state = empty_state(dir.path());
        state.focus = FocusId::Pane(PaneId(1));
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &base_dyn,
            tasks: &tasks,
            notify: &notify,
            target: FocusId::Pane(PaneId(1)),
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(
            undo_step_with_elevated(&mut cx, false, Some(elevated_dyn)),
            Outcome::Handled
        );
        let id = tasks.snapshot()[0].id;
        let view = tasks.wait(id, TIMEOUT).expect("the undo task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(base_dyn.stat(&at).is_err(), "the undo removed the entry");
        (base.removes(), elevated_storage.removes())
    }

    #[test]
    fn an_elevated_undo_uses_the_elevated_storage_and_a_normal_undo_uses_the_base() {
        let (base_removes, elevated_removes) = run_elevated_create_undo(true);
        assert!(base_removes.is_empty(), "the base storage runs no item");
        assert_eq!(
            elevated_removes.len(),
            1,
            "the elevated storage runs the plan"
        );

        let (base_removes, elevated_removes) = run_elevated_create_undo(false);
        assert_eq!(base_removes.len(), 1, "the base storage runs the plan");
        assert!(
            elevated_removes.is_empty(),
            "the elevated storage runs no item"
        );
    }

    #[test]
    fn a_partial_task_records_the_items_that_completed() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = engine_with_journal(&storage, home.path());
        let mut items = Vec::new();
        for index in 0..2 {
            let from = write_file(&*storage, dir.path(), &format!("source-{index}.bin"), 3);
            items.push(PlanItem {
                from,
                to: Location::new_local(dir.path().join(format!("target-{index}.bin"))),
                policy: ConflictPolicy::Replace,
            });
        }
        items.push(PlanItem {
            from: Location::new_local(dir.path().join("missing.bin")),
            to: Location::new_local(dir.path().join("target-2.bin")),
            policy: ConflictPolicy::Replace,
        });
        let id = tasks.submit(
            Plan {
                kind: PlanKind::Copy,
                items,
                total_bytes: None,
            },
            Priority::User,
        );
        let view = tasks.wait(id, TIMEOUT).expect("the copy task ends");
        assert!(matches!(view.state, TaskState::Failed(_)));

        let records = tasks.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert!(records[0].partial);
        assert_eq!(records[0].kind, JournalKind::Copy);
        assert_eq!(records[0].items.len(), 2);

        let mut state = empty_state(dir.path());
        assert_eq!(
            run_command(&FileUndo, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 2);
        assert_eq!(views[1].kind, PlanKind::Delete);
    }

    #[test]
    fn the_history_command_opens_and_closes_the_overlay() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = engine_with_journal(&storage, home.path());
        let mut state = empty_state(dir.path());

        assert_eq!(
            run_command(&UndoHistory, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(state.undo_history_open);
        assert_eq!(
            run_command(&UndoHistory, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(!state.undo_history_open);
    }

    #[test]
    fn a_new_operation_clears_the_redo_stack() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let tasks = engine_with_journal(&storage, home.path());
        let at = Location::new_local(dir.path().join("gone.txt"));
        let id = tasks
            .with_journal(|journal| {
                journal.append(NewRecord::done(
                    JournalKind::Trash,
                    vec![wire_item(&at, None, 0, 0)],
                ))
            })
            .expect("the engine holds a journal")
            .expect("the record");
        let mut state = empty_state(dir.path());

        assert_eq!(
            run_command(&FileUndo, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.undo.redos, vec![id]);

        tasks
            .with_journal(|journal| {
                journal.append(NewRecord::done(
                    JournalKind::Copy,
                    vec![wire_item(&at, Some(&at), 0, 0)],
                ))
            })
            .expect("the engine holds a journal")
            .expect("the second record");
        assert_eq!(
            state.undo.redos,
            vec![id],
            "the view waits for the next run"
        );

        assert_eq!(
            run_command(&UndoHistory, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(state.undo.redos.is_empty());
        assert_eq!(state.undo.records.len(), 2);
    }

    #[test]
    fn the_create_and_opener_commands_hold_their_ids_and_groups() {
        let commands = create_commands();
        let rows = [
            ("file:create-dir", "New directory"),
            ("file:create-file", "New file"),
            ("file:create-symlink", "New symlink"),
            ("file:create-hardlink", "New hard link"),
            ("file:open-with", "Open with"),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), Group::File);
            assert!(command.default_keys().is_empty());
        }
        assert_eq!(file_commands().len(), 12);
    }

    #[test]
    fn each_create_command_asks_for_a_name() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &[]);
        let commands: Vec<Box<dyn Command>> = vec![
            Box::new(FileCreateDir),
            Box::new(FileCreateFile),
            Box::new(FileCreateSymlink),
            Box::new(FileCreateHardlink),
        ];
        let prompts = [
            "New directory name",
            "New file name",
            "New symlink name",
            "New hard link name",
        ];
        for (command, prompt) in commands.iter().zip(prompts) {
            assert_eq!(
                run_command(&**command, &mut state, &storage, &tasks),
                Outcome::NeedsInput(InputSpec::with_initial(prompt, ""))
            );
        }
        assert_eq!(
            run_command(&FileOpenWith, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::with_initial("Open with", ""))
        );
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn a_create_file_runs_with_the_answered_name() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &[]);
        assert_eq!(
            run_answered(
                &FileCreateFile,
                &mut state,
                &tasks,
                "New file name",
                "new.txt"
            ),
            Outcome::Handled
        );
        assert!(dir.path().join("new.txt").is_file());
    }

    #[test]
    fn a_create_appends_one_record_and_undo_removes_the_entry() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let home = tempfile::tempdir().expect("the state home");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = engine_with_journal(&storage, home.path());
        let mut state = pane_state(dir.path(), &[]);
        assert_eq!(
            run_answered_on(
                &FileCreateFile,
                &mut state,
                &storage,
                &tasks,
                "New file name",
                "new.txt"
            ),
            Outcome::Handled
        );
        let at = Location::new_local(dir.path().join("new.txt"));
        assert!(storage.stat(&at).is_ok());
        let records = tasks.journal_records().expect("the journal records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, JournalKind::Create);
        assert_eq!(records[0].items.len(), 1);
        assert_eq!(
            crate::undo::location_of(&records[0].items[0].from),
            Some(at.clone())
        );
        assert_eq!(records[0].items[0].to, None);

        assert_eq!(
            run_command(&FileUndo, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let id = tasks.snapshot()[0].id;
        let view = tasks.wait(id, TIMEOUT).expect("the undo task ends");
        assert_eq!(view.state, TaskState::Done);
        assert!(
            storage.stat(&at).is_err(),
            "the undo removed the created entry"
        );
        let records = tasks.journal_records().expect("the journal records");
        assert_eq!(records[0].state, JournalState::Undone);
    }

    #[test]
    fn apply_create_makes_a_directory_a_file_a_symlink_and_a_hard_link() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage = Local::new();
        let at = Location::new_local(dir.path());
        let source = write_file(&storage, dir.path(), "source.txt", 3);

        let made = apply_create(&storage, CreateKind::Dir, &at, "new-dir", None)
            .expect("the directory is made");
        assert!(storage.stat(&made).is_ok());

        let made = apply_create(&storage, CreateKind::File, &at, "new.txt", None)
            .expect("the file is made");
        assert!(storage.stat(&made).is_ok());

        let link = apply_create(
            &storage,
            CreateKind::Symlink,
            &at,
            "soft.txt",
            Some(&source),
        )
        .expect("the symlink is made");
        let entry = storage.stat(&link).expect("the symlink exists");
        assert!(entry.link_to.is_some());

        let link = apply_create(
            &storage,
            CreateKind::HardLink,
            &at,
            "hard.txt",
            Some(&source),
        )
        .expect("the hard link is made");
        assert!(storage.stat(&link).is_ok());
        assert_eq!(storage.stat(&source).expect("the source exists").size, 3);
    }

    #[test]
    fn a_link_create_without_a_source_entry_is_rejected() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage = Local::new();
        let at = Location::new_local(dir.path());
        for kind in [CreateKind::Symlink, CreateKind::HardLink] {
            let error = apply_create(&storage, kind, &at, "link", None)
                .expect_err("the call rejects a link without a source");
            assert_eq!(error.kind, ErrorKind::Conflict);
        }
    }

    #[test]
    fn the_opener_action_takes_a_mime_rule_over_a_suffix_rule() {
        let rules = bower_config::config::Opener::default().rules;
        let at = Location::new_local("/tmp");
        let file = Entry::file("a.rs");
        assert_eq!(
            opener_action(&rules, &file, &at, None),
            Some(OpenAction::Run("code /tmp/a.rs".to_string()))
        );
        assert_eq!(
            opener_action(&rules, &file, &at, Some("inode/directory")),
            Some(OpenAction::SelfOpen)
        );
        assert_eq!(opener_action(&[], &file, &at, None), None);
    }

    #[test]
    fn a_close_on_the_last_tab_is_rejected() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&TabClose, &mut state, &storage, &tasks),
            Outcome::rejected("the last tab stays open")
        );
        assert_eq!(state.tabs.len(), 1);
    }

    #[test]
    fn a_new_tab_reads_the_directory_of_the_active_tab() {
        let (dir, storage) = local_tree();
        storage
            .write(&Location::new_local(dir.path().join("a")), b"")
            .expect("write the test row");
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&TabNew, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let tab = state.active_tab().expect("the new tab");
        assert_eq!(tab.id, TabId(2));
        assert_eq!(
            tab.focused().expect("the pane").at,
            Location::new_local(dir.path())
        );
        assert_eq!(tab.focused().expect("the pane").listing.entries.len(), 1);
    }

    #[test]
    fn the_tab_commands_hold_their_ids_and_groups() {
        let commands = tab_commands();
        let rows = [
            ("tab:new", "New tab"),
            ("tab:close", "Close tab"),
            ("tab:close-others", "Close other tabs"),
            ("tab:rename", "Rename tab"),
            ("tab:swap", "Swap tabs"),
            ("tab:next", "Next tab"),
            ("tab:prev", "Previous tab"),
            ("tab:select", "Select a tab"),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), Group::Tab);
            assert!(!command.default_keys().is_empty());
        }
    }

    #[test]
    fn a_tab_rename_asks_for_the_name() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        state.tabs[0].title = "Work".to_string();
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target: FocusId::Pane(PaneId(1)),
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(
            TabRename.run(&mut cx),
            Outcome::NeedsInput(InputSpec::with_initial("Tab name", "Work"))
        );
    }

    #[test]
    fn a_tab_new_adds_one_tab() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        let at = state.tabs[0].focused().expect("the first pane").at.clone();
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target: FocusId::Pane(PaneId(1)),
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        assert_eq!(TabNew.run(&mut cx), Outcome::Handled);
        assert_eq!(state.tabs.len(), 2);
        assert_eq!(state.active, 1);
        assert_eq!(state.tabs[1].id, TabId(2));
        let tab = state.active_tab().expect("the new tab");
        assert_eq!(tab.len(), 1);
        assert_eq!(tab.focused().expect("the pane").at, at);
    }

    #[test]
    fn the_paste_keeps_the_mark_set() {
        assert_eq!(marks_after_one_run(false), 2);
        assert_eq!(marks_after_one_run(true), 2);
    }

    /// One sidebar row with the given kind.
    fn sidebar_place(name: &str, path: &str, kind: PlaceKind) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new("dir"),
            at: Location::new_local(path),
            kind,
        }
    }

    /// One state with a fixed Home row and the given favorite rows.
    fn sidebar_state(favorites: &[(&str, &str)]) -> AppState {
        let mut state = state();
        let mut places = vec![sidebar_place("Home", "/home/ada", PlaceKind::Fixed)];
        for (name, path) in favorites {
            places.push(sidebar_place(name, path, PlaceKind::Favorite));
        }
        state.sidebar.places = places;
        state
    }

    #[test]
    fn a_sidebar_cursor_step_leaves_the_pane_rows_alone() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let notify = Notifier::new();
        let mut state = state();
        state.focus = FocusId::Sidebar;
        state.sidebar.places = vec![
            Place {
                name: "Home".to_string(),
                icon: bower_shared::IconId::new("home"),
                at: Location::new_local("/tmp"),
                kind: PlaceKind::Fixed,
            },
            Place {
                name: "Work".to_string(),
                icon: bower_shared::IconId::new("dir"),
                at: Location::new_local("/var"),
                kind: PlaceKind::Favorite,
            },
        ];
        let before = state
            .active_tab()
            .and_then(|tab| tab.panes.get(&tab.focus))
            .map(|pane| pane.cursor);
        {
            let preview_rules = preview::PreviewRules::default();
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                tasks: &tasks,
                notify: &notify,
                target: FocusId::Sidebar,
                shell_template: "",
                terminal_template: "",
                opener_rules: &[],
                preview: &preview_rules,
                answer: None,
            };
            assert_eq!(SidebarCursorDown.run(&mut cx), Outcome::Handled);
            // A pane command refuses the sidebar focus, so `j` cannot move a
            // hidden pane (R-13, D-32).
            assert!(matches!(CursorDown.run(&mut cx), Outcome::Rejected(_)));
        }
        assert_eq!(state.sidebar.cursor, 1);
        let after = state
            .active_tab()
            .and_then(|tab| tab.panes.get(&tab.focus))
            .map(|pane| pane.cursor);
        assert_eq!(before, after);
    }

    #[test]
    fn the_favorite_commands_hold_their_ids_and_groups() {
        let commands = sidebar_commands();
        let rows = [
            ("sidebar:favorite-add", "Add a favorite", Group::File),
            ("sidebar:favorite-remove", "Remove a favorite", Group::File),
            ("sidebar:favorite-rename", "Rename a favorite", Group::File),
            ("sidebar:favorite-move-up", "Move up", Group::File),
            ("sidebar:favorite-move-down", "Move down", Group::File),
            ("sidebar:cursor-down", "Next place", Group::Navigate),
            ("sidebar:cursor-up", "Previous place", Group::Navigate),
            ("sidebar:goto", "Open the place", Group::Navigate),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title, group)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), group);
            assert!(!command.default_keys().is_empty());
        }
    }

    #[test]
    fn a_favorite_add_asks_for_the_name_of_the_pane_directory() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &["a.txt"]);
        let name = dir
            .path()
            .file_name()
            .expect("the directory name")
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            run_command(&FavoriteAdd, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::with_initial("Favorite name", name))
        );
    }

    #[test]
    fn a_favorite_remove_on_a_fixed_row_is_rejected() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = sidebar_state(&[]);
        assert_eq!(
            run_command(&FavoriteRemove, &mut state, &storage, &tasks),
            Outcome::rejected("the sidebar row is not a favorite")
        );
        assert_eq!(state.sidebar.places.len(), 1);
    }

    #[test]
    fn a_favorite_remove_drops_the_row_at_the_cursor() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
        state.sidebar.cursor = 1;
        assert_eq!(
            run_command(&FavoriteRemove, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let names: Vec<String> = crate::sidebar::favorite_rows(&state.sidebar)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, vec!["Notes".to_string()]);
    }

    #[test]
    fn a_favorite_rename_asks_for_the_current_name() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
        state.sidebar.cursor = 2;
        assert_eq!(
            run_command(&FavoriteRename, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::with_initial("Favorite name", "Notes"))
        );
    }

    #[test]
    fn a_favorite_move_down_reorders_two_rows() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
        state.sidebar.cursor = 1;
        assert_eq!(
            run_command(&FavoriteMoveDown, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            crate::sidebar::favorite_rows(&state.sidebar),
            vec![
                ("Notes".to_string(), "/notes".to_string()),
                ("Work".to_string(), "/work".to_string()),
            ]
        );
    }

    #[test]
    fn a_favorite_move_up_reorders_two_rows() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = sidebar_state(&[("Work", "/work"), ("Notes", "/notes")]);
        state.sidebar.cursor = 2;
        assert_eq!(
            run_command(&FavoriteMoveUp, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            crate::sidebar::favorite_rows(&state.sidebar),
            vec![
                ("Notes".to_string(), "/notes".to_string()),
                ("Work".to_string(), "/work".to_string()),
            ]
        );
    }

    /// Run one command with the two template values and give the outcome.
    fn run_app_command(
        command: &dyn Command,
        state: &mut AppState,
        shell_template: &str,
        terminal_template: &str,
    ) -> Outcome {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let target = state.focus;
        let notify = Notifier::new();
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target,
            shell_template,
            terminal_template,
            opener_rules: &[],
            preview: &preview_rules,
            answer: None,
        };
        command.run(&mut cx)
    }

    #[test]
    fn the_app_commands_hold_their_ids_and_groups() {
        let commands = app_commands();
        let rows = [
            ("app:shell", "Shell command", &[][..]),
            ("app:terminal", "Terminal", &[][..]),
            ("app:palette", "Command palette", &[":"][..]),
            ("input:context-menu", "Context menu", &["Ctrl+Shift+M"][..]),
            ("app:quit", "Quit", &["q"][..]),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title, keys)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), Group::App);
            assert_eq!(command.default_keys(), keys);
        }
    }

    #[test]
    fn the_context_menu_command_opens_the_menu_at_the_first_row() {
        let mut state = state();
        state.menu_open = false;
        state.menu_cursor = 5;
        assert_eq!(
            run_app_command(&InputContextMenu, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(state.menu_open);
        assert_eq!(state.menu_cursor, 0);
    }

    #[test]
    fn the_palette_command_toggles_the_flag_and_clears_the_query() {
        let mut state = state();
        state.palette_query = "tab".to_string();
        state.palette_cursor = 3;
        assert_eq!(
            run_app_command(&AppPalette, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(state.palette_open);
        assert!(state.palette_query.is_empty());
        assert_eq!(state.palette_cursor, 0);
        assert_eq!(
            run_app_command(&AppPalette, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(!state.palette_open);
    }

    #[test]
    fn the_palette_command_closes_the_task_list() {
        let mut state = state();
        state.tasks_open = true;
        assert_eq!(
            run_app_command(&AppPalette, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(state.palette_open);
        assert!(!state.tasks_open);
        assert_eq!(
            run_app_command(&AppPalette, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(!state.palette_open);
        assert!(!state.tasks_open);
    }

    #[test]
    fn the_task_list_command_closes_the_palette() {
        let mut state = state();
        state.palette_open = true;
        state.palette_query = "tab".to_string();
        state.palette_cursor = 2;
        assert_eq!(
            run_app_command(&TaskList, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(state.tasks_open);
        assert!(!state.palette_open);
        assert!(state.palette_query.is_empty());
        assert_eq!(state.palette_cursor, 0);
        assert_eq!(
            run_app_command(&TaskList, &mut state, "", ""),
            Outcome::Handled
        );
        assert!(!state.tasks_open);
        assert!(!state.palette_open);
    }

    #[test]
    fn a_shell_command_asks_for_the_command_text() {
        let mut state = state();
        assert_eq!(
            run_app_command(&AppShell, &mut state, "$SHELL -l", ""),
            Outcome::NeedsInput(InputSpec::with_initial("Shell command", "$SHELL -l"))
        );
    }

    #[test]
    fn a_shell_command_runs_the_answered_text() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert_eq!(
            run_answered(
                &AppShell,
                &mut state,
                &tasks,
                "Shell command",
                "ls -l | head"
            ),
            Outcome::Handled
        );
        let spec = state
            .open_request
            .take()
            .expect("the frame starts the child");
        assert_eq!(spec.program, "sh");
        assert_eq!(
            spec.args,
            vec!["-c".to_string(), "ls -l | head".to_string()]
        );
    }

    #[test]
    fn a_tab_rename_runs_with_the_answered_name() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        let title = state.tabs[0].title.clone();
        assert_eq!(
            run_answered(&TabRename, &mut state, &tasks, "Tab name", "work"),
            Outcome::Handled
        );
        assert_eq!(state.tabs[0].title, "work");
        assert_ne!(state.tabs[0].title, title);
    }

    #[test]
    fn a_filter_runs_with_the_answered_pattern() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert_eq!(
            run_answered(&ViewFilter, &mut state, &tasks, "Filter pattern", "*.txt"),
            Outcome::Handled
        );
        let pane = state.focused_pane().expect("the test focuses a pane");
        let tab = state.active_tab().expect("the tab is there");
        assert!(
            tab.panes
                .get(&pane)
                .is_some_and(|pane| pane.filter.is_some())
        );
    }

    /// Run one command on a focused pane with one answered row.
    ///
    /// The caller owns the engine, so the test reads the tasks of the run
    /// through `tasks.snapshot()` (R-27, R-70).
    fn run_answered(
        command: &dyn Command,
        state: &mut AppState,
        tasks: &TaskEngine,
        prompt: &str,
        text: &str,
    ) -> Outcome {
        state.focus = FocusId::Pane(PaneId(1));
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let target = state.focus;
        let notify = Notifier::new();
        let answer = Answer::new(prompt, text);
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state,
            storage: &storage,
            notify: &notify,
            tasks,
            target,
            shell_template: "$SHELL -l",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: Some(&answer),
        };
        command.run(&mut cx)
    }

    #[test]
    fn the_ask_helper_answers_its_prompt_and_asks_without_one() {
        let mut state = state();
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let notify = Notifier::new();
        let answer = Answer::new("Tab name", "work");
        let preview_rules = preview::PreviewRules::default();
        let cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            notify: &notify,
            tasks: &tasks,
            target: FocusId::Pane(PaneId(1)),
            shell_template: "$SHELL -l",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: Some(&answer),
        };
        assert_eq!(cx.ask("Tab name", "").as_deref(), Ok("work"));
        assert_eq!(
            cx.ask("Filter pattern", ""),
            Err(Outcome::NeedsInput(InputSpec::with_initial(
                "Filter pattern",
                ""
            )))
        );
    }

    #[test]
    fn an_empty_template_is_rejected() {
        let mut state = state();
        assert_eq!(
            run_app_command(&AppShell, &mut state, "", ""),
            Outcome::rejected("the config holds no command")
        );
        assert_eq!(
            run_app_command(&AppTerminal, &mut state, "", ""),
            Outcome::rejected("the config holds no command")
        );
    }

    #[test]
    fn a_terminal_starts_the_child_and_returns() {
        let mut state = state();
        assert_eq!(
            run_app_command(&AppTerminal, &mut state, "", "true"),
            Outcome::Handled
        );
    }

    #[test]
    fn a_shell_spec_holds_the_pane_directory() {
        let dir = Location::new_local("/tmp");
        let spec = shell_spec("ls", &dir);
        assert_eq!(spec.program, "sh");
        assert_eq!(spec.args, vec!["-c".to_string(), "ls".to_string()]);
        assert_eq!(spec.cwd, dir.path);
    }

    /// One state with one pane and three rows, one of them hidden.
    fn view_state() -> AppState {
        pane_state(Path::new("/tmp"), &[".hidden", "b.rs", "a.txt"])
    }

    /// The focused pane of the active tab.
    fn pane_of(state: &AppState) -> &Pane {
        state
            .active_tab()
            .expect("the active tab")
            .focused()
            .expect("the focused pane")
    }

    /// The drawn names of the focused pane.
    fn rows_of(state: &AppState) -> Vec<String> {
        pane_of(state)
            .listing
            .entries
            .iter()
            .map(|entry| entry.name_lossy().into_owned())
            .collect()
    }

    /// Run one view command over one state with a local backend.
    fn run_view(command: &dyn Command, state: &mut AppState) -> Outcome {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        run_command(command, state, &storage, &tasks)
    }

    #[test]
    fn the_view_list_holds_eight_commands() {
        let commands = view_commands();
        let rows = [
            ("view:sort-name", "Sort by name"),
            ("view:sort-size", "Sort by size"),
            ("view:sort-mtime", "Sort by time"),
            ("view:sort-ext", "Sort by extension"),
            ("view:sort-reverse", "Reverse the order"),
            ("view:filter", "Filter"),
            ("view:toggle-hidden", "Hidden files"),
            ("view:cycle-linemode", "Row columns"),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), Group::View);
            let chords: &[&str] = if id == "view:toggle-hidden" {
                &[".", ", h"]
            } else {
                &[]
            };
            assert_eq!(command.default_keys(), chords, "{id}");
        }
    }

    #[test]
    fn the_five_focus_and_hidden_rows_hold_the_shipped_chords() {
        let cases: [(&str, &dyn Command, &[&str]); 5] = [
            ("focus:left", &FocusLeft, &["Ctrl+w h", "Ctrl+h"]),
            ("focus:right", &FocusRight, &["Ctrl+w l", "Ctrl+l"]),
            ("focus:up", &FocusUp, &["Ctrl+w k", "Ctrl+k"]),
            ("focus:down", &FocusDown, &["Ctrl+w j", "Ctrl+j"]),
            ("view:toggle-hidden", &ToggleHidden, &[".", ", h"]),
        ];
        let rows = crate::rows();
        for (id, command, chords) in cases {
            assert_eq!(command.default_keys(), chords, "{id}");
            let row = rows
                .iter()
                .find(|row| row.id == id)
                .unwrap_or_else(|| panic!("the table holds no row for {id}"));
            assert_eq!(row.chords, chords, "{id}");
        }
    }

    #[test]
    fn each_sort_command_sets_the_pane_key() {
        let cases: [(&dyn Command, SortKey); 4] = [
            (&SortName, SortKey::Name),
            (&SortSize, SortKey::Size),
            (&SortMtime, SortKey::Mtime),
            (&SortExt, SortKey::Ext),
        ];
        for (command, key) in cases {
            let mut state = view_state();
            assert_eq!(run_view(command, &mut state), Outcome::Handled);
            assert_eq!(pane_of(&state).sort, key);
            assert_eq!(rows_of(&state).len(), 2);
        }
    }

    #[test]
    fn the_reverse_command_flips_the_pane_order() {
        let mut state = view_state();
        assert_eq!(run_view(&SortReverse, &mut state), Outcome::Handled);
        assert!(pane_of(&state).reverse);
        assert_eq!(rows_of(&state), ["b.rs", "a.txt"]);
        assert_eq!(run_view(&SortReverse, &mut state), Outcome::Handled);
        assert!(!pane_of(&state).reverse);
        assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
    }

    #[test]
    fn a_sort_survives_a_tab_switch() {
        let mut state = view_state();
        let second = Tab::new(
            TabId(2),
            Pane::new(PaneId(2), Listing::empty(Location::new_local("/var"), 0)),
        );
        state.tabs.push(second);
        assert_eq!(run_view(&SortSize, &mut state), Outcome::Handled);
        assert!(tabs::activate(&mut state, 1));
        assert!(tabs::activate(&mut state, 0));
        let pane = state.tabs[0].panes.get(&PaneId(1)).expect("the first pane");
        assert_eq!(pane.sort, SortKey::Size);
        assert_eq!(pane.at.path, std::path::Path::new("/tmp"));
    }

    #[test]
    fn the_hidden_command_flips_the_pane_and_gives_every_row_back() {
        let mut state = view_state();
        assert_eq!(run_view(&ToggleHidden, &mut state), Outcome::Handled);
        assert!(pane_of(&state).show_hidden);
        assert_eq!(rows_of(&state), [".hidden", "a.txt", "b.rs"]);
        assert_eq!(run_view(&ToggleHidden, &mut state), Outcome::Handled);
        assert!(!pane_of(&state).show_hidden);
        assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
    }

    #[test]
    fn the_linemode_command_walks_four_values() {
        let mut state = view_state();
        let mut seen = vec![state.linemode];
        for _ in 0..4 {
            assert_eq!(run_view(&CycleLinemode, &mut state), Outcome::Handled);
            seen.push(state.linemode);
        }
        assert_eq!(
            seen,
            [
                LineMode::Name,
                LineMode::Permissions,
                LineMode::Size,
                LineMode::Time,
                LineMode::Name,
            ]
        );
    }

    #[test]
    fn the_filter_command_asks_for_a_pattern() {
        let mut state = view_state();
        assert_eq!(
            run_view(&ViewFilter, &mut state),
            Outcome::NeedsInput(InputSpec::with_initial("Filter pattern", ""))
        );
        // The boot rows drop the hidden entry, because `show_hidden` is off
        // until the dot key (R-35).
        assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
    }

    #[test]
    fn a_filter_keeps_the_matching_rows() {
        let mut state = view_state();
        apply_filter(&mut state, "*.txt").expect("the pattern parses");
        assert_eq!(
            pane_of(&state).filter.as_ref().map(Glob::pattern),
            Some("*.txt")
        );
        assert_eq!(rows_of(&state), ["a.txt"]);
    }

    #[test]
    fn an_empty_pattern_gives_the_rows_back() {
        let mut state = view_state();
        apply_filter(&mut state, "*.txt").expect("the pattern parses");
        apply_filter(&mut state, "").expect("the empty pattern clears the filter");
        assert!(pane_of(&state).filter.is_none());
        assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
    }

    #[test]
    fn a_bad_pattern_gives_an_error_and_keeps_the_rows() {
        let mut state = view_state();
        let error = apply_filter(&mut state, "[").expect_err("the class has no end");
        assert_eq!(error.kind, ErrorKind::Parse);
        assert!(pane_of(&state).filter.is_none());
        assert_eq!(rows_of(&state), ["a.txt", "b.rs"]);
    }

    /// One local backend over a fresh test directory.
    fn local_tree() -> (tempfile::TempDir, Arc<dyn Storage>) {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        (dir, storage)
    }

    /// One state with one pane at `dir` and the real rows of that directory.
    fn local_state(dir: &Path, storage: &Arc<dyn Storage>) -> AppState {
        let at = Location::new_local(dir);
        let listing = storage.read_dir(&at).expect("the test read");
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    /// Put the cursor of the focused pane on the row of `name`.
    fn put_cursor_on(state: &mut AppState, name: &str) {
        let pane = state
            .active_tab_mut()
            .expect("the active tab")
            .focused_mut()
            .expect("the focused pane");
        pane.cursor = pane
            .listing
            .entries
            .iter()
            .position(|entry| entry.name_lossy() == name)
            .unwrap_or_else(|| panic!("the pane holds the row {name}"));
    }

    /// The cursor of the focused pane.
    fn cursor_of(state: &AppState) -> usize {
        pane_of(state).cursor
    }

    #[test]
    fn the_navigation_list_answers_the_ids_and_chords_of_the_table() {
        let commands = crate::nav_commands();
        let rows = crate::rows();
        assert_eq!(commands.len(), 23);
        for command in commands {
            let id = command.id().as_str();
            let row = rows
                .iter()
                .find(|row| row.id == id)
                .unwrap_or_else(|| panic!("the table holds the row {id}"));
            assert_eq!(command.title(), row.title, "{id}");
            assert_eq!(command.group(), row.group, "{id}");
            assert_eq!(command.default_keys(), row.chords, "{id}");
            assert!(!command.default_keys().is_empty(), "{id}");
        }
    }

    #[test]
    fn a_cursor_step_moves_one_row_and_a_page_step_moves_by_page_rows() {
        let (dir, storage) = local_tree();
        for name in ["a", "b", "c", "d", "e"] {
            storage
                .write(&Location::new_local(dir.path().join(name)), b"")
                .expect("write the test row");
        }
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(state.page_rows, 40);

        assert_eq!(
            run_command(&CursorDown, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 1);
        assert_eq!(
            run_command(&CursorUp, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 0);
        assert_eq!(
            run_command(&CursorBottom, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 4);
        assert_eq!(
            run_command(&CursorDown, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 4);
        assert_eq!(
            run_command(&CursorTop, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 0);

        state.page_rows = 2;
        assert_eq!(
            run_command(&CursorPageDown, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 2);
        assert_eq!(
            run_command(&CursorPageDown, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 4);
        assert_eq!(
            run_command(&CursorPageUp, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 2);
        assert_eq!(
            run_command(&CursorPageUp, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(cursor_of(&state), 0);
    }

    #[test]
    fn entering_a_directory_moves_the_pane_and_records_the_history() {
        let (dir, storage) = local_tree();
        let sub = dir.path().join("sub");
        storage
            .create_dir(&Location::new_local(&sub))
            .expect("make the test directory");
        storage
            .write(&Location::new_local(sub.join("inner.txt")), b"")
            .expect("write the inner row");
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        put_cursor_on(&mut state, "sub");
        assert_eq!(
            run_command(&PaneEnter, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let pane = pane_of(&state);
        assert_eq!(pane.at, Location::new_local(&sub));
        assert_eq!(pane.history.back_len(), 1);
        assert_eq!(rows_of(&state), ["inner.txt"]);
    }

    #[test]
    fn a_text_entry_asks_for_an_open_request() {
        let (dir, storage) = local_tree();
        storage
            .write(&Location::new_local(dir.path().join("a.txt")), b"")
            .expect("write the test row");
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        put_cursor_on(&mut state, "a.txt");
        let rules = bower_config::config::Opener::default().rules;
        assert_eq!(
            run_with_rules(&PaneEnter, &mut state, &storage, &tasks, &rules),
            Outcome::Handled
        );
        let path = Location::new_local(dir.path()).join("a.txt").to_string();
        let text = open_text(&state);
        assert!(text.contains("xdg-open"));
        assert!(text.contains(&path));
        assert_eq!(
            state.open_request.as_ref().expect("the request").cwd,
            dir.path()
        );
        assert_eq!(pane_of(&state).at, Location::new_local(dir.path()));
    }

    #[test]
    fn a_path_with_a_single_quote_is_rejected() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let mut state = pane_state(dir.path(), &["a'b.txt"]);
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let rules = bower_config::config::Opener::default().rules;
        assert_eq!(
            run_with_rules(&PaneEnter, &mut state, &storage, &tasks, &rules),
            Outcome::rejected("the path holds a quote character")
        );
        assert!(state.open_request.is_none());
    }

    #[test]
    fn a_self_rule_rejects_a_file_as_a_directory() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let mut state = pane_state(dir.path(), &["a.txt"]);
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let rules = [OpenerRule {
            mime: None,
            suffix: Some("txt".to_string()),
            open: "self".to_string(),
        }];
        assert_eq!(
            run_with_rules(&PaneEnter, &mut state, &storage, &tasks, &rules),
            Outcome::rejected("the entry is a directory")
        );
        assert!(state.open_request.is_none());
    }

    #[test]
    fn a_suffix_rule_builds_the_command_text() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let mut state = pane_state(dir.path(), &["a.txt"]);
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let rules = [OpenerRule {
            mime: None,
            suffix: Some("txt".to_string()),
            open: "view {path}".to_string(),
        }];
        assert_eq!(
            run_with_rules(&PaneEnter, &mut state, &storage, &tasks, &rules),
            Outcome::Handled
        );
        let path = Location::new_local(dir.path()).join("a.txt").to_string();
        let text = open_text(&state);
        assert!(text.contains("view"));
        assert!(text.contains(&path));
    }

    #[test]
    fn the_parent_command_reads_the_parent_directory() {
        let (dir, storage) = local_tree();
        let sub = dir.path().join("sub");
        storage
            .create_dir(&Location::new_local(&sub))
            .expect("make the test directory");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = local_state(&sub, &storage);
        assert_eq!(
            run_command(&PaneParent, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(pane_of(&state).at, Location::new_local(dir.path()));
        assert_eq!(rows_of(&state), ["sub"]);

        let mut root = local_state(Path::new("/"), &storage);
        assert_eq!(
            run_command(&PaneParent, &mut root, &storage, &tasks),
            Outcome::rejected("the pane is at the root")
        );
    }

    #[test]
    fn a_split_makes_two_panes_and_a_second_split_is_rejected() {
        let (dir, storage) = local_tree();
        storage
            .write(&Location::new_local(dir.path().join("a")), b"")
            .expect("write the test row");
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&SplitV, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let tab = state.active_tab().expect("the active tab");
        assert_eq!(tab.len(), 2);
        assert!(matches!(
            tab.root,
            Node::Split {
                axis: Axis::Horizontal,
                ..
            }
        ));
        let new = *tab.root.leaves().last().expect("the new leaf");
        assert_eq!(
            tab.panes[&new].listing.entries.len(),
            1,
            "the new pane reads the directory"
        );
        assert_eq!(
            run_command(&SplitH, &mut state, &storage, &tasks),
            Outcome::rejected("the first release holds two panes (conflict)")
        );
    }

    #[test]
    fn a_split_moves_the_focus_to_the_new_pane() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&SplitV, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let tab = state.active_tab().expect("the tab");
        assert_eq!(tab.focus, PaneId(2));
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
    }

    #[test]
    fn a_close_from_the_sidebar_closes_the_focused_pane() {
        let (dir, storage) = local_tree();
        let mut state = split_state(dir.path(), &storage, Axis::Horizontal);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        state.focus = FocusId::Sidebar;
        assert_eq!(
            run_command(&PaneClose, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.active_tab().expect("the tab").len(), 1);
    }

    #[test]
    fn a_pane_swap_reverses_the_two_leaves() {
        let (dir, storage) = local_tree();
        let mut state = split_state(dir.path(), &storage, Axis::Horizontal);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let before = state.active_tab().expect("the tab").root.leaves();
        assert_eq!(before.len(), 2);
        assert_eq!(
            run_command(&PaneSwap, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let after = state.active_tab().expect("the tab").root.leaves();
        assert_eq!(after, vec![before[1], before[0]]);
        assert_eq!(state.active_tab().expect("the tab").focus, before[0]);
    }

    #[test]
    fn a_pane_swap_on_one_pane_is_rejected() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&PaneSwap, &mut state, &storage, &tasks),
            Outcome::rejected("the tab holds one pane")
        );
    }

    #[test]
    fn a_focus_step_crosses_the_split_and_rejects_the_other_axis() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&SplitV, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
        assert_eq!(
            run_command(&FocusLeft, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
        assert_eq!(
            run_command(&FocusUp, &mut state, &storage, &tasks),
            Outcome::rejected("the focus holds no second pane in that direction")
        );
        assert_eq!(
            run_command(&FocusNext, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
    }

    /// One state of two panes across one split on `axis`, and the focus on
    /// pane one.
    fn split_state(dir: &Path, storage: &Arc<dyn Storage>, axis: Axis) -> AppState {
        let mut state = local_state(dir, storage);
        let tab = state.active_tab_mut().expect("the active tab");
        tab.split(axis, 0.5).expect("the first split");
        state
    }

    #[test]
    fn a_focus_step_walks_the_regions() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));

        assert_eq!(
            run_command(&FocusLeft, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Sidebar);
        assert_eq!(
            run_command(&FocusRight, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn a_focus_step_stops_at_the_ends_of_the_walk() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));

        state.focus = FocusId::Sidebar;
        assert_eq!(
            run_command(&FocusLeft, &mut state, &storage, &tasks),
            Outcome::rejected("the focus holds no region in that direction")
        );
        assert_eq!(state.focus, FocusId::Sidebar);

        state.focus = FocusId::Pane(PaneId(1));
        assert_eq!(
            run_command(&FocusRight, &mut state, &storage, &tasks),
            Outcome::rejected("the focus holds no region in that direction")
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn a_side_by_side_split_leaves_the_left_pane_to_the_sidebar() {
        let (dir, storage) = local_tree();
        let mut state = split_state(dir.path(), &storage, Axis::Horizontal);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));

        assert_eq!(
            run_command(&FocusLeft, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Sidebar);

        state.focus = FocusId::Pane(PaneId(2));
        assert_eq!(
            run_command(&FocusRight, &mut state, &storage, &tasks),
            Outcome::rejected("the focus holds no region in that direction")
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
    }

    #[test]
    fn a_split_pane_crosses_before_the_regions() {
        let (dir, storage) = local_tree();
        let mut state = split_state(dir.path(), &storage, Axis::Horizontal);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));

        assert_eq!(
            run_command(&FocusRight, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(2)));
        assert_eq!(
            run_command(&FocusLeft, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn a_vertical_split_does_not_answer_the_sideways_focus() {
        let (dir, storage) = local_tree();
        let mut state = split_state(dir.path(), &storage, Axis::Vertical);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));

        assert_eq!(
            run_command(&FocusLeft, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.focus, FocusId::Sidebar);
    }

    #[test]
    fn a_close_gives_the_space_back_and_moves_the_app_focus() {
        let (dir, storage) = local_tree();
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&PaneClose, &mut state, &storage, &tasks),
            Outcome::rejected("the last pane stays open (conflict)")
        );
        assert_eq!(
            run_command(&SplitV, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            run_command(&PaneClose, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let tab = state.active_tab().expect("the active tab");
        assert_eq!(tab.len(), 1);
        assert_eq!(tab.focus, PaneId(1));
        assert_eq!(state.focus, FocusId::Pane(PaneId(1)));
    }

    #[test]
    fn the_history_commands_step_between_the_places() {
        let (dir, storage) = local_tree();
        let sub = dir.path().join("sub");
        storage
            .create_dir(&Location::new_local(&sub))
            .expect("make the test directory");
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        put_cursor_on(&mut state, "sub");
        assert_eq!(
            run_command(&PaneEnter, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            run_command(&PaneHistoryBack, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(pane_of(&state).at, Location::new_local(dir.path()));
        assert_eq!(
            run_command(&PaneHistoryForward, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(pane_of(&state).at, Location::new_local(&sub));
        assert_eq!(
            run_command(&PaneHistoryBack, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(pane_of(&state).at, Location::new_local(dir.path()));
        assert_eq!(
            run_command(&PaneHistoryBack, &mut state, &storage, &tasks),
            Outcome::rejected("the history holds no earlier place")
        );
        assert_eq!(
            run_command(&PaneHistoryForward, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(pane_of(&state).at, Location::new_local(&sub));
        assert_eq!(
            run_command(&PaneHistoryForward, &mut state, &storage, &tasks),
            Outcome::rejected("the history holds no later place")
        );
    }

    #[test]
    fn a_toggle_marks_the_cursor_row_and_moves_the_cursor_down() {
        let (dir, storage) = local_tree();
        let sub = dir.path().join("sub");
        storage
            .create_dir(&Location::new_local(&sub))
            .expect("make the test directory");
        storage
            .write(&Location::new_local(dir.path().join("a.txt")), b"")
            .expect("write the test row");
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        put_cursor_on(&mut state, "a.txt");
        assert_eq!(
            run_command(&SelectToggle, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.marks.len(), 1);
        assert!(
            state
                .marks
                .contains(&Location::new_local(dir.path().join("a.txt")))
        );
        assert_eq!(cursor_of(&state), 1, "the cursor moved one row down");

        assert_eq!(
            run_command(&SelectToggle, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.marks.len(), 2);
        assert!(state.marks.contains(&Location::new_local(&sub)));
        assert_eq!(
            run_command(&PaneEnter, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(state.marks.contains(&Location::new_local(&sub)));
    }

    #[test]
    fn the_mark_commands_mark_the_matching_rows() {
        let (dir, storage) = local_tree();
        for name in ["a.txt", "b.rs", "c.rs"] {
            storage
                .write(&Location::new_local(dir.path().join(name)), b"")
                .expect("write the test row");
        }
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));

        assert_eq!(
            run_command(&SelectAll, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.marks.len(), 3);
        assert_eq!(
            run_command(&SelectNone, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(state.marks.is_empty());
        assert_eq!(
            run_command(&SelectInvert, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.marks.len(), 3);
        assert_eq!(
            run_command(&SelectNone, &mut state, &storage, &tasks),
            Outcome::Handled
        );

        put_cursor_on(&mut state, "b.rs");
        assert_eq!(
            run_command(&SelectSameExt, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            state.marks.sorted(),
            vec![
                Location::new_local(dir.path().join("b.rs")),
                Location::new_local(dir.path().join("c.rs")),
            ]
        );
        state.marks.clear();

        assert_eq!(
            run_answered(&SelectGlob, &mut state, &tasks, "Select pattern", "*.txt"),
            Outcome::Handled
        );
        assert_eq!(
            state.marks.sorted(),
            vec![Location::new_local(dir.path().join("a.txt"))]
        );
    }

    #[test]
    fn the_visual_command_marks_the_rows_of_the_range() {
        let (dir, storage) = local_tree();
        for name in ["a", "b", "c"] {
            storage
                .write(&Location::new_local(dir.path().join(name)), b"")
                .expect("write the test row");
        }
        let mut state = local_state(dir.path(), &storage);
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        assert_eq!(
            run_command(&SelectVisual, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.visual_start, Some(0));
        assert!(state.marks.is_empty());
        assert_eq!(
            run_command(&CursorBottom, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            run_command(&SelectVisual, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.visual_start, None);
        assert_eq!(state.marks.len(), 3);
        assert_eq!(
            run_command(&SelectVisual, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(
            run_command(&InputCancel, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert_eq!(state.visual_start, None);
        assert_eq!(state.marks.len(), 3);
        assert_eq!(
            run_command(&SelectClear, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(state.marks.is_empty());
    }

    #[test]
    fn the_shipped_keymap_binds_the_four_pane_keys() {
        let keymap = bower_config::Keymap::from_text(
            Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .expect("the shipped keymap parses");
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the shipped keymap builds");
        let prefix = crate::parse_sequence("Ctrl+w p").expect("the chord parses");
        let children = bindings.children(crate::Section::Mgr, prefix.chords());
        let ids: Vec<&str> = children
            .iter()
            .filter_map(|(_, id)| id.map(crate::CommandId::as_str))
            .collect();
        assert_eq!(ids.len(), 4, "{children:?}");
        for id in ["pane:close", "view:split-h", "view:split-v", "pane:swap"] {
            assert!(ids.contains(&id), "{id}");
        }
    }

    #[test]
    fn the_shipped_keymap_binds_the_tab_group() {
        let keymap = bower_config::Keymap::from_text(
            Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .expect("the shipped keymap parses");
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the shipped keymap builds");
        let prefix = crate::parse_sequence("Ctrl+w t").expect("the chord parses");
        let children = bindings.children(crate::Section::Mgr, prefix.chords());
        let ids: Vec<&str> = children
            .iter()
            .filter_map(|(_, id)| id.map(crate::CommandId::as_str))
            .collect();
        assert_eq!(ids.len(), 4, "{children:?}");
        for id in ["tab:new", "tab:close", "tab:close-others", "tab:rename"] {
            assert!(ids.contains(&id), "{id}");
        }
    }

    #[test]
    fn the_shipped_keymap_still_binds_the_navigation_chords() {
        let keymap = bower_config::Keymap::from_text(
            Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .expect("the shipped keymap parses");
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the shipped keymap builds");
        let cases = [
            ("j", "cursor:down"),
            ("k", "cursor:up"),
            ("Ctrl+w h", "focus:left"),
            ("Ctrl+h", "focus:left"),
            ("Ctrl+l", "focus:right"),
            ("Ctrl+k", "focus:up"),
            ("Ctrl+j", "focus:down"),
            ("H", "pane:history-back"),
        ];
        for (text, id) in cases {
            let sequence = crate::parse_sequence(text).expect("the chord parses");
            assert_eq!(
                bindings.lookup(crate::Section::Mgr, &sequence),
                Some(CommandId(id)),
                "{text}"
            );
        }
    }

    #[test]
    fn d_and_d_shift_d_reach_file_trash() {
        let keymap = bower_config::Keymap::default();
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the default chords build");
        for text in ["d", "D"] {
            let sequence = crate::parse_sequence(text).expect("the chord parses");
            assert_eq!(
                bindings.lookup(crate::Section::Mgr, &sequence),
                Some(CommandId("file:trash")),
                "{text}"
            );
        }
    }

    #[test]
    fn the_shipped_keymap_holds_one_ctrl_h_row() {
        let keymap = bower_config::Keymap::from_text(
            Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .expect("the shipped keymap parses");
        let wanted = crate::parse_sequence("C-h").expect("the chord parses");
        let rows: Vec<(&str, &str)> = keymap
            .entries()
            .filter(|(_, chord, _)| {
                crate::parse_sequence(chord).is_ok_and(|sequence| sequence == wanted)
            })
            .map(|(section, _, command)| (section, command))
            .collect();
        assert_eq!(rows, vec![("mgr", "focus:left")]);
    }

    /// Run one command with an answer and a named storage.
    fn run_answered_on(
        command: &dyn Command,
        state: &mut AppState,
        storage: &Arc<dyn Storage>,
        tasks: &TaskEngine,
        prompt: &str,
        text: &str,
    ) -> Outcome {
        state.focus = FocusId::Pane(PaneId(1));
        let target = state.focus;
        let notify = Notifier::new();
        let answer = Answer::new(prompt, text);
        let preview_rules = preview::PreviewRules::default();
        let mut cx = CmdCtx {
            state,
            storage,
            tasks,
            notify: &notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview_rules,
            answer: Some(&answer),
        };
        command.run(&mut cx)
    }

    /// The SHA-256 digest of `abc`.
    const ABC_DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// The SHA-256 digest of no bytes.
    const EMPTY_DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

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
    fn metadata_25_mark_properties_view() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        for index in 0..25 {
            state
                .marks
                .insert(Location::new_local(format!("/tmp/item-{index:02}.txt")));
        }
        assert_eq!(
            run_command(&FileProperties, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        assert!(state.properties_open);
        assert_eq!(state.properties.len(), 20);
        assert_eq!(state.properties_rest, 5);
        assert_eq!(
            state.properties.first(),
            Some(&Location::new_local("/tmp/item-00.txt"))
        );
    }

    #[test]
    fn metadata_checksum_plan_from_two_marks() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let first = write_file(&*storage, dir.path(), "a.txt", 0);
        storage.write(&first, b"abc").expect("write the first file");
        let second = write_file(&*storage, dir.path(), "b.txt", 0);
        let mut state = local_state(dir.path(), &storage);
        state.marks.insert(second.clone());
        state.marks.insert(first.clone());
        assert_eq!(
            run_command(&FileChecksum, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Checksum);
        assert_eq!(state.checksums.len(), 2);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the checksum task ends");
        assert_eq!(view.state, TaskState::Done);
        state.sync_task_results(&tasks);
        assert_eq!(state.checksums[0].at, first);
        assert_eq!(state.checksums[0].digest, ABC_DIGEST);
        assert_eq!(state.checksums[1].at, second);
        assert_eq!(state.checksums[1].digest, EMPTY_DIGEST);
    }

    #[test]
    fn metadata_folder_size_plan() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let target = Location::new_local(dir.path().join("tree"));
        storage.create_dir(&target).expect("make the tree");
        storage
            .write(&target.join("a.bin"), &[1u8; 4])
            .expect("write the first file");
        let nested = target.join("sub");
        storage.create_dir(&nested).expect("make the subtree");
        storage
            .write(&nested.join("b.bin"), &[2u8; 6])
            .expect("write the second file");
        let mut state = local_state(dir.path(), &storage);
        state.marks.insert(target.clone());
        assert_eq!(
            run_command(&FileFolderSize, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::FolderSize);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the size task ends");
        assert_eq!(view.state, TaskState::Done);
        state.sync_task_results(&tasks);
        assert_eq!(state.dir_sizes.get(&target), Some(&10));
    }

    #[test]
    fn metadata_symlink_directory_target_enters() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let real = Location::new_local(dir.path().join("real"));
        storage.create_dir(&real).expect("make the real folder");
        let link = Location::new_local(dir.path().join("link"));
        storage.symlink(&real, &link).expect("make the link");
        let mut state = local_state(dir.path(), &storage);
        put_cursor_on(&mut state, "link");
        assert_eq!(
            run_command(&PaneFollowLink, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let pane = state
            .active_tab()
            .expect("the tab")
            .focused()
            .expect("the pane");
        assert_eq!(pane.at, real);
    }

    #[test]
    fn metadata_symlink_file_target_opens_the_parent_with_the_cursor() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let real = write_file(&*storage, dir.path(), "real.txt", 3);
        let sub = Location::new_local(dir.path().join("sub"));
        storage.create_dir(&sub).expect("make the sub folder");
        let link = sub.join("link.txt");
        storage.symlink(&real, &link).expect("make the link");
        let mut state = local_state(&sub.path, &storage);
        put_cursor_on(&mut state, "link.txt");
        assert_eq!(
            run_command(&PaneFollowLink, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let pane = state
            .active_tab()
            .expect("the tab")
            .focused()
            .expect("the pane");
        assert_eq!(pane.at, Location::new_local(dir.path()));
        assert_eq!(
            pane.current().map(|entry| entry.name_lossy().into_owned()),
            Some("real.txt".to_string())
        );
    }

    #[test]
    fn metadata_symlink_broken_link_is_rejected() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let missing = Location::new_local(dir.path().join("missing.txt"));
        let link = Location::new_local(dir.path().join("broken"));
        storage.symlink(&missing, &link).expect("make the link");
        let mut state = local_state(dir.path(), &storage);
        put_cursor_on(&mut state, "broken");
        let outcome = run_command(&PaneFollowLink, &mut state, &storage, &tasks);
        let Outcome::Rejected(reason) = outcome else {
            panic!("the broken link gives no rejection");
        };
        assert!(reason.contains("target"), "{reason}");
        let pane = state
            .active_tab()
            .expect("the tab")
            .focused()
            .expect("the pane");
        assert_eq!(pane.at, Location::new_local(dir.path()));
    }

    #[test]
    fn metadata_execute_refusal_without_execute_bit() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let at = write_file(&*storage, dir.path(), "script.sh", 3);
        storage.set_perms(&at, 0o644).expect("the file mode");
        let mut state = local_state(dir.path(), &storage);
        put_cursor_on(&mut state, "script.sh");
        let outcome = run_command(&FileExecute, &mut state, &storage, &tasks);
        let Outcome::Rejected(reason) = outcome else {
            panic!("the execute gives no rejection");
        };
        assert!(reason.contains("execute bit"), "{reason}");
        assert!(state.open_request.is_none());
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn metadata_execute_asks_for_a_confirm_then_sets_the_request() {
        let dir = tempfile::tempdir().expect("the test directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let at = write_file(&*storage, dir.path(), "script.sh", 3);
        storage.set_perms(&at, 0o755).expect("the file mode");
        let mut state = local_state(dir.path(), &storage);
        put_cursor_on(&mut state, "script.sh");
        assert_eq!(
            run_command(&FileExecute, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::confirm("Execute this file? [Y/n]", true))
        );
        assert!(state.open_request.is_none());
        assert_eq!(
            run_answered_on(
                &FileExecute,
                &mut state,
                &storage,
                &tasks,
                "Execute this file? [Y/n]",
                "yes"
            ),
            Outcome::Handled
        );
        let request = state.open_request.as_ref().expect("the execute request");
        assert_eq!(request.program, at.path.to_string_lossy());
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

    #[test]
    fn metadata_copy_path_and_uri_write_lines() {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        state.marks.insert(Location::new_local("/tmp/a file.txt"));
        state.marks.insert(Location::new_local("/tmp/b.txt"));
        let clipboard = StubClipboard::default();
        let (outcome, _) = run_clipboard(
            |cx, clip| copy_paths(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        assert_eq!(
            clipboard.written(),
            vec!["'/tmp/a file.txt'\n/tmp/b.txt\n".to_string()]
        );
        let clipboard = StubClipboard::default();
        let (outcome, _) = run_clipboard(
            |cx, clip| copy_names(cx, clip),
            &mut state,
            &storage,
            &tasks,
            &clipboard,
        );
        assert_eq!(outcome, Outcome::Handled);
        assert_eq!(clipboard.written(), vec!["a file.txt\nb.txt\n".to_string()]);
    }

    #[test]
    fn metadata_commands_hold_chords_and_palette_rows() {
        let commands = metadata_commands();
        assert_eq!(commands.len(), 13);
        let rows = crate::rows();
        for command in &commands {
            let id = command.id().as_str();
            let row = rows
                .iter()
                .find(|row| row.id == id)
                .unwrap_or_else(|| panic!("the catalog holds no row for {id}"));
            assert_eq!(row.title, command.title(), "{id}");
            assert_eq!(row.group, command.group(), "{id}");
            assert_eq!(row.chords, command.default_keys(), "{id}");
            assert!(!command.default_keys().is_empty(), "{id}");
            assert!(command.in_palette(), "{id}");
            assert!(
                command.available(&crate::command::PaletteContext::local()),
                "{id}"
            );
        }
    }

    /// One backend that denies every read to the user (R-139).
    struct DeniedStorage {
        inner: Local,
    }

    impl DeniedStorage {
        fn new() -> Self {
            Self {
                inner: Local::new(),
            }
        }
    }

    impl Storage for DeniedStorage {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            self.inner.read_dir(at)
        }

        fn stat(&self, at: &Location) -> Result<Entry> {
            Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
        }

        fn read_prefix(&self, at: &Location, _max: u64) -> Result<Vec<u8>> {
            Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
        }

        fn read(&self, at: &Location, range: Range<u64>) -> Result<BoxReader> {
            self.inner.read(at, range)
        }

        fn write(&self, at: &Location, data: &[u8]) -> Result<()> {
            self.inner.write(at, data)
        }

        fn create_dir(&self, at: &Location) -> Result<()> {
            self.inner.create_dir(at)
        }

        fn create_file(&self, at: &Location) -> Result<()> {
            self.inner.create_file(at)
        }

        fn remove(&self, at: &Location) -> Result<()> {
            self.inner.remove(at)
        }

        fn trash(&self, at: &Location) -> Result<()> {
            self.inner.trash(at)
        }

        fn rename(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.rename(from, to)
        }

        fn copy(&self, from: &Location, to: &Location, watch: Progress) -> Result<()> {
            self.inner.copy(from, to, watch)
        }

        fn symlink(&self, target: &Location, at: &Location) -> Result<()> {
            self.inner.symlink(target, at)
        }

        fn hard_link(&self, from: &Location, to: &Location) -> Result<()> {
            self.inner.hard_link(from, to)
        }

        fn free_space(&self, at: &Location) -> Result<Option<u64>> {
            self.inner.free_space(at)
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            self.inner.mounts()
        }

        fn watch(&self, at: &Location, sink: WatchSink) -> Result<WatcherHandle> {
            self.inner.watch(at, sink)
        }
    }

    /// One root-mode pane with the rows `names` at `/tmp`.
    fn root_mode_state(names: &[&str]) -> AppState {
        let mut state = pane_state(Path::new("/tmp"), names);
        state
            .active_tab_mut()
            .expect("the active tab")
            .focused_mut()
            .expect("the focused pane")
            .root = true;
        state
    }

    #[test]
    fn root_mode_elevate_rejects_an_archive_pane() {
        let mut state = state();
        state
            .active_tab_mut()
            .expect("the active tab")
            .focused_mut()
            .expect("the focused pane")
            .at = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/"),
        );
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let outcome = run_command(&PaneElevate, &mut state, &storage, &tasks);
        assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
    }

    #[test]
    fn root_mode_elevate_rejects_a_remote_pane() {
        let mut state = state();
        state
            .active_tab_mut()
            .expect("the active tab")
            .focused_mut()
            .expect("the focused pane")
            .at = Location::from_parts(
            Scheme::Ssh {
                alias: "host".to_string(),
            },
            PathBuf::from("/srv"),
        );
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let outcome = run_command(&PaneElevate, &mut state, &storage, &tasks);
        assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
    }

    #[test]
    fn root_mode_refuses_a_shell_terminal_and_execute() {
        let mut state = root_mode_state(&["a.bin"]);
        let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let commands: [&dyn Command; 3] = [&AppShell, &AppTerminal, &FileExecute];
        for command in commands {
            let outcome = run_command(command, &mut state, &storage, &tasks);
            assert!(
                matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")),
                "{}",
                command.id()
            );
            assert!(state.open_request.is_none());
        }
    }

    #[test]
    fn root_mode_refuses_a_checksum_of_an_unreadable_entry() {
        let mut state = root_mode_state(&["secret.txt"]);
        let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let outcome = run_command(&FileChecksum, &mut state, &storage, &tasks);
        assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
        assert!(state.checksums.is_empty());
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn root_mode_refuses_a_folder_size_of_an_unreadable_entry() {
        let mut state = root_mode_state(&["secret"]);
        let storage: Arc<dyn Storage> = Arc::new(DeniedStorage::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let outcome = run_command(&FileFolderSize, &mut state, &storage, &tasks);
        assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
        assert!(state.dir_sizes.is_empty());
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn trash_commands_hold_their_ids_groups_and_chords() {
        let commands = trash_commands();
        let rows = [
            ("trash:browse", "Browse the trash", ",T"),
            ("trash:restore", "Restore from trash", ",u"),
            ("trash:empty", "Empty the trash", ",E"),
        ];
        assert_eq!(commands.len(), rows.len());
        for (command, (id, title, chord)) in commands.iter().zip(rows) {
            assert_eq!(command.id().as_str(), id);
            assert_eq!(command.title(), title);
            assert_eq!(command.group(), Group::File);
            assert_eq!(command.default_keys(), &[chord]);
        }
    }

    #[test]
    fn trash_commands_browse_path_uses_xdg_data_home_then_home() {
        let xdg = std::ffi::OsStr::new("/data");
        let home = std::ffi::OsStr::new("/home/ada");
        let empty = std::ffi::OsStr::new("");
        assert_eq!(
            trash_files_dir_of(Some(xdg), Some(home)),
            Some(Location::new_local("/data/Trash/files"))
        );
        assert_eq!(
            trash_files_dir_of(Some(empty), Some(home)),
            Some(Location::new_local("/home/ada/.local/share/Trash/files"))
        );
        assert_eq!(
            trash_files_dir_of(None, Some(home)),
            Some(Location::new_local("/home/ada/.local/share/Trash/files"))
        );
        assert_eq!(trash_files_dir_of(None, Some(empty)), None);
        assert_eq!(trash_files_dir_of(None, None), None);
    }

    #[test]
    fn trash_commands_browse_rejects_a_missing_folder() {
        let record = Arc::new(RecordStorage::new());
        if let Some(at) = trash_files_dir() {
            record.missing_read_dir(&at);
        }
        let storage: Arc<dyn Storage> = record;
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert_eq!(
            run_command(&TrashBrowse, &mut state, &storage, &tasks),
            Outcome::rejected("the trash folder does not exist")
        );
        let pane = state
            .active_tab()
            .expect("the tab")
            .focused()
            .expect("the pane");
        assert_eq!(pane.at, Location::new_local("/tmp"));
    }

    #[test]
    fn trash_commands_browse_moves_the_pane_to_the_trash() {
        let Some(expected) = trash_files_dir() else {
            return;
        };
        let record = Arc::new(RecordStorage::new());
        record.empty_read_dir(&expected);
        let storage: Arc<dyn Storage> = record;
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert_eq!(
            run_command(&TrashBrowse, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let pane = state
            .active_tab()
            .expect("the tab")
            .focused()
            .expect("the pane");
        assert_eq!(pane.at, expected);
    }

    #[test]
    fn trash_commands_restore_refuses_an_empty_item_list() {
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert!(matches!(
            run_command(&TrashRestore, &mut state, &storage, &tasks),
            Outcome::Rejected(_)
        ));
        assert!(record.restores().is_empty());
        assert!(tasks.snapshot().is_empty());
    }

    #[test]
    fn trash_commands_restore_yes_calls_storage_and_notes_the_count() {
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let home = tempfile::tempdir().expect("the state home");
        let tasks = engine_with_journal(&storage, home.path());
        let mut state = state();
        let first = Location::new_local("/tmp/trash/files/one.txt");
        let second = Location::new_local("/tmp/trash/files/two.txt");
        state.marks.insert(first.clone());
        state.marks.insert(second.clone());
        assert_eq!(
            run_command(&TrashRestore, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::RestoreTrash);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the restore task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.done, 2);
        assert_eq!(view.total, Some(2));
        assert_eq!(record.restores(), vec![vec![first, second]]);
        assert!(
            tasks
                .journal_records()
                .expect("the journal records")
                .is_empty()
        );
        let notices = tasks.take_notices();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Info);
        assert!(notices[0].text.contains('2'), "{}", notices[0].text);
        assert!(tasks.take_notices().is_empty());
    }

    #[test]
    fn trash_commands_restore_unknown_mark_gives_the_message() {
        let record = Arc::new(RecordStorage::new());
        record.fail_restores("the mark names no trash item");
        let storage: Arc<dyn Storage> = record;
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let dir = tempfile::tempdir().expect("the test directory");
        let mut state = pane_state(dir.path(), &["one.txt"]);
        assert_eq!(
            run_command(&TrashRestore, &mut state, &storage, &tasks),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the restore task ends");
        assert_eq!(
            view.state,
            TaskState::Failed("the mark names no trash item".to_string())
        );
        let notices = tasks.take_notices();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert_eq!(notices[0].text, "the mark names no trash item");
        assert!(tasks.take_notices().is_empty());
    }

    #[test]
    fn trash_commands_empty_no_runs_nothing() {
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = state();
        assert_eq!(
            run_answered_on(
                &TrashEmpty,
                &mut state,
                &storage,
                &tasks,
                "Empty the trash? [y/N]",
                "no"
            ),
            Outcome::Handled
        );
        assert_eq!(record.empties(), 0);
        assert!(tasks.snapshot().is_empty());
        assert!(tasks.take_notices().is_empty());
    }

    #[test]
    fn trash_commands_empty_yes_calls_storage_and_notes_the_count() {
        let record = Arc::new(RecordStorage::new());
        let storage: Arc<dyn Storage> = record.clone();
        let home = tempfile::tempdir().expect("the state home");
        let tasks = engine_with_journal(&storage, home.path());
        let mut state = state();
        assert_eq!(
            run_command(&TrashEmpty, &mut state, &storage, &tasks),
            Outcome::NeedsInput(InputSpec::confirm("Empty the trash? [y/N]", false))
        );
        assert_eq!(record.empties(), 0);
        assert_eq!(
            run_answered_on(
                &TrashEmpty,
                &mut state,
                &storage,
                &tasks,
                "Empty the trash? [y/N]",
                "yes"
            ),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::EmptyTrash);
        let view = tasks
            .wait(views[0].id, TIMEOUT)
            .expect("the empty task ends");
        assert_eq!(view.state, TaskState::Done);
        assert_eq!(view.done, 2);
        assert_eq!(view.total, Some(2));
        assert_eq!(record.empties(), 1);
        assert!(
            tasks
                .journal_records()
                .expect("the journal records")
                .is_empty()
        );
        let notices = tasks.take_notices();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Info);
        assert!(notices[0].text.contains('2'), "{}", notices[0].text);
        assert!(tasks.take_notices().is_empty());
    }
}
