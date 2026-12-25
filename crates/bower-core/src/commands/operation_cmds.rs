//! Properties, checksum, folder size, copy path and name, follow link, execute, and device commands.

use bower_fs::Storage;
use bower_shared::{Kind, Location};

use crate::FocusId;
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
use crate::process::{ProcessSpec, SpawnMode};
use crate::register::{Clipboard, WaylandClipboard, item_list};
use crate::state::{ChecksumRow, PROPERTIES_CAP};
use crate::task::Priority;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;
use super::nav_cmds::{cursor_entry, move_pane};

#[derive(Clone, Copy, Debug, Default)]
/// Open the properties overlay for the item list (R-114).
///
/// The default chord `Ctrl+i` lives in `keymap.toml` and in design section
/// 9.1. The state keeps the first 20 entries and the count of the rest.
pub struct FileProperties;

impl Command for FileProperties {
    command_meta!("file:properties", "Properties", Group::File, &["Ctrl+i"]);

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
pub(super) fn item_plan(kind: PlanKind, sources: Vec<Location>) -> Plan {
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

#[derive(Clone, Copy, Debug, Default)]
/// Submit one SHA-256 task for the item list (R-117).
///
/// The default chord `,C` lives in `keymap.toml` and in design section 9.1.
pub struct FileChecksum;

impl Command for FileChecksum {
    command_meta!("file:checksum", "Checksum", Group::File, &[",C"]);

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

#[derive(Clone, Copy, Debug, Default)]
/// Submit one folder-size task for the item list (R-126).
///
/// The default chord `,z` lives in `keymap.toml` and in design section 9.1.
pub struct FileFolderSize;

impl Command for FileFolderSize {
    command_meta!("file:folder-size", "Folder size", Group::File, &[",z"]);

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
pub(crate) fn copy_paths(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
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
pub(super) fn quote_path(path: &str) -> String {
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
pub(crate) fn copy_names(cx: &mut CmdCtx, clipboard: &dyn Clipboard) -> Outcome {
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

#[derive(Clone, Copy, Debug, Default)]
/// Copy the path of each item to the system clipboard (R-119).
///
/// The default chord `Ctrl+Shift+C` lives in `keymap.toml` and in design
/// section 9.1.
pub struct FileCopyPath;

impl Command for FileCopyPath {
    command_meta!(
        "file:copy-path",
        "Copy path",
        Group::File,
        &["Ctrl+Shift+C"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        copy_paths(cx, &WaylandClipboard)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Copy the name of each item to the system clipboard (R-119).
///
/// The default chord `,N` lives in `keymap.toml` and in design section 9.1.
pub struct FileCopyName;

impl Command for FileCopyName {
    command_meta!("file:copy-name", "Copy name", Group::File, &[",N"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        copy_names(cx, &WaylandClipboard)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the pane to the target of the cursor symlink (R-120).
///
/// The default chord `,l` lives in `keymap.toml` and in design section 9.1.
pub struct PaneFollowLink;

impl Command for PaneFollowLink {
    command_meta!("pane:follow-link", "Follow link", Group::View, &[",l"]);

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
    let target = match link_target(cx.storage.as_ref(), &at) {
        Ok(target) => target,
        Err(outcome) => return outcome,
    };
    let target_entry = match cx.storage.stat(&target) {
        Ok(entry) => entry,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    if target_entry.kind == Kind::Dir {
        return move_pane(cx, target);
    }
    focus_link_file(cx, &target)
}

/// The target location of the symlink at `at` (R-120).
fn link_target(storage: &dyn Storage, at: &Location) -> std::result::Result<Location, Outcome> {
    let entry = storage
        .stat(at)
        .map_err(|error| Outcome::rejected(error.to_string()))?;
    let Some(link_to) = entry.link_to else {
        return Err(Outcome::rejected("the symlink holds no target"));
    };
    match storage.stat(&link_to) {
        Ok(_) => Ok(link_to),
        Err(error) => relative_link_target(at, &link_to)
            .filter(|candidate| storage.stat(candidate).is_ok())
            .ok_or_else(|| {
                Outcome::rejected(format!("the symlink target is gone: {}", error.message))
            }),
    }
}

/// Move to the folder of a link file and put the cursor on it (R-120).
fn focus_link_file(cx: &mut CmdCtx, target: &Location) -> Outcome {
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

/// The parent-relative target of a raw relative symlink target (R-120).
///
/// `Local::stat` joins a relative target to the parent folder. A test fake
/// can still give the raw relative text, so this fallback joins it to the
/// parent folder.
fn relative_link_target(link: &Location, target: &Location) -> Option<Location> {
    if !target.path.is_relative() {
        return None;
    }
    let parent = link.parent()?;
    Some(parent.join(&target.path))
}

#[derive(Clone, Copy, Debug, Default)]
/// Run one executable file after a confirm row (R-127).
///
/// The default chord `,R` lives in `keymap.toml` and in design section 9.1.
pub struct FileExecute;

impl Command for FileExecute {
    command_meta!("file:execute", "Execute", Group::File, &[",R"]);

    /// An archive rejects execute (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        guarded(cx, execute_file)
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

/// Run one device action on a worker (R-116).
fn device_action(
    cx: &mut CmdCtx,
    label: &'static str,
    action: impl FnOnce(&Location) -> bower_shared::Result<String> + Send + 'static,
) -> Outcome {
    let at = match device_target(cx) {
        Ok(at) => at,
        Err(outcome) => return outcome,
    };
    cx.tasks
        .submit_blocking(label, Priority::User, Box::new(move || action(&at)));
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Mount the file system of the mount row or mount point (R-116).
///
/// The default chord `,M` lives in `keymap.toml` and in design section 9.1.
pub struct DeviceMount;

impl Command for DeviceMount {
    command_meta!("device:mount", "Mount", Group::File, &[",M"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        device_action(cx, "device:mount", |at| {
            bower_fs::device::mount(at)?;
            Ok("the file system mounts".to_string())
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Unmount the file system of the mount row or mount point (R-116).
///
/// The default chord `,U` lives in `keymap.toml` and in design section 9.1.
pub struct DeviceUnmount;

impl Command for DeviceUnmount {
    command_meta!("device:unmount", "Unmount", Group::File, &[",U"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        device_action(cx, "device:unmount", |at| {
            bower_fs::device::unmount(at)?;
            Ok("the file system unmounts".to_string())
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Eject the drive of the mount row or mount point (R-116).
///
/// The default chord `,X` lives in `keymap.toml` and in design section 9.1.
pub struct DeviceEject;

impl Command for DeviceEject {
    command_meta!("device:eject", "Eject", Group::File, &[",X"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        device_action(cx, "device:eject", |at| {
            bower_fs::device::eject(at)?;
            Ok("the drive ejects".to_string())
        })
    }
}
