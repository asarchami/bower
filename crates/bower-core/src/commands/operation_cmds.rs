//! Properties, checksum, folder size, copy path and name, follow link, execute, and device commands.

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
