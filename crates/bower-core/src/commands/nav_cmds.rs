//! Cursor, pane, focus, split, swap, and root commands.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use bower_fs::ElevatedStorage;
use bower_shared::{Kind, Location, PaneId, Scheme};

use crate::FocusId;
use crate::layout::{Axis, Crossing, Tab};
use crate::opener::{self, OpenAction};
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind, keep_both_name};
use crate::preview::{self};
use crate::process::{ProcessSpec, SpawnMode};
use crate::state::{AppState, RuntimeConfig};
use crate::task::Priority;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

// The navigation commands of wave 9. The catalog holds the same chords, so a
// reset writes the design text (R-48, D-38).

#[derive(Clone, Copy, Debug)]
/// One cursor move inside the focused pane (R-3).
pub(super) enum CursorStep {
    Down,
    Up,
    Top,
    Bottom,
    PageDown,
    PageUp,
}

/// Move the cursor of the focused pane and keep it inside the row count.
pub(super) fn step_cursor(cx: &mut CmdCtx, step: CursorStep) -> Outcome {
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

#[derive(Clone, Copy, Debug, Default)]
/// Move the cursor of the focused pane one row down (R-3).
pub struct CursorDown;

impl Command for CursorDown {
    command_meta!("cursor:down", "Down", Group::Navigate, &["j", "Down"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Down)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the cursor of the focused pane one row up (R-3).
pub struct CursorUp;

impl Command for CursorUp {
    command_meta!("cursor:up", "Up", Group::Navigate, &["k", "Up"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Up)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Put the cursor of the focused pane on the first row (R-3).
pub struct CursorTop;

impl Command for CursorTop {
    command_meta!("cursor:top", "Top", Group::Navigate, &["gg"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Top)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Put the cursor of the focused pane on the last row (R-3).
pub struct CursorBottom;

impl Command for CursorBottom {
    command_meta!("cursor:bottom", "Bottom", Group::Navigate, &["G"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::Bottom)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the cursor of the focused pane down by one page (R-3).
pub struct CursorPageDown;

impl Command for CursorPageDown {
    command_meta!(
        "cursor:page-down",
        "Page down",
        Group::Navigate,
        &["Ctrl+d", "PageDown"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_cursor(cx, CursorStep::PageDown)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the cursor of the focused pane up by one page (R-3).
pub struct CursorPageUp;

impl Command for CursorPageUp {
    command_meta!(
        "cursor:page-up",
        "Page up",
        Group::Navigate,
        &["Ctrl+u", "PageUp"]
    );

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
    if is_remote_scheme(&to) {
        return move_pane_remote(cx, to);
    }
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

/// Submit one remote directory read for the focused pane (D-14).
fn move_pane_remote(cx: &mut CmdCtx, to: Location) -> Outcome {
    let Some(pane_id) = cx.state.focused_pane() else {
        return Outcome::rejected("the pane is gone");
    };
    let Some((tab_id, generation)) = cx.state.active_tab().and_then(|tab| {
        tab.panes
            .get(&pane_id)
            .map(|pane| (tab.id, pane.listing.generation))
    }) else {
        return Outcome::rejected("the pane is gone");
    };
    let bound = crate::ssh::rebind(cx.state, &to);
    let Scheme::Ssh { session, .. } = &bound.scheme else {
        return Outcome::rejected("the destination is not a remote place");
    };
    let session = *session;
    submit_remote_listing(cx, tab_id, pane_id, session, generation, bound);
    Outcome::Handled
}

/// Move the focused pane to a place that the history answers (R-10).
///
/// `Pane::move_to` records the place that the pane leaves and clears the
/// forward stack. The history step already moves both stacks, so this call
/// gives them back after the move.
fn history_move(cx: &mut CmdCtx, to: Location) -> Outcome {
    if is_remote_scheme(&to) {
        return move_pane_remote(cx, to);
    }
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
/// A single quote inside the path becomes `'\''` in the quoted text (R-11,
/// AG-3).
fn shell_path(path: &str) -> String {
    let plain = !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+@,:%=".contains(c));
    if plain {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// True when MIME detection can run the local `xdg-mime` fallback (R-9).
pub(super) fn mime_fallback_allowed(at: &Location) -> bool {
    matches!(at.scheme, Scheme::Local)
}

/// Ask the view to open one file (R-36, D-43).
///
/// The call reads the `[opener]` rules. A matching rule gives the command
/// text. No matching rule gives `xdg-open`. The call stores the description
/// in `open_request`, so a test runs with no child process. `temp` is true
/// when `at` is the runtime temp file of an archive entry (R-124).
fn open_entry(cx: &mut CmdCtx, at: &Location, temp: bool) -> Outcome {
    let path = at.to_string();
    let cwd = at.parent().unwrap_or_else(|| at.clone()).path;
    let suffix = at.path.extension().and_then(|extension| extension.to_str());
    let has_mime_rules = cx.opener_rules.iter().any(|rule| rule.mime.is_some());
    let mime = if has_mime_rules {
        bower_fs::mime::detect_mime(&at.path, mime_fallback_allowed(at))
    } else {
        None
    };
    let mut request = match opener::resolve(cx.opener_rules, suffix, mime.as_deref()) {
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
/// The call starts no child. The task engine runs the plan. When the beside
/// target folder exists, the call asks for the conflict policy first (R-8,
/// A-6).
fn extract_archive(cx: &mut CmdCtx, at: Location) -> Outcome {
    let beside = cx.state.config.extract_beside;
    let mut to = extract_target_with(&at, beside);
    if beside && cx.storage.stat(&to).is_ok() {
        let choice = match conflict_choice(cx, &at, &to, 1) {
            Ok(choice) => choice,
            Err(outcome) => return outcome,
        };
        match choice.policy {
            ConflictPolicy::Replace => {}
            ConflictPolicy::KeepBoth => {
                let Some(parent) = to.parent() else {
                    return Outcome::rejected("the extract target has no parent folder");
                };
                let Some(name) = to.file_name().map(|name| name.to_os_string()) else {
                    return Outcome::rejected("the extract target has no name");
                };
                let taken = |candidate: &OsStr| cx.storage.stat(&parent.join(candidate)).is_ok();
                to = parent.join(keep_both_name(&name, &taken));
            }
            ConflictPolicy::Skip => return Outcome::Handled,
            ConflictPolicy::Ask => {
                return Outcome::rejected("the answer names no conflict policy");
            }
        }
    }
    let item = PlanItem {
        from: at,
        to,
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
/// The call uses the default `extract_beside = true` rule. The preview tests
/// call this wrapper.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn extract_target(at: &Location) -> Location {
    extract_target_with(at, true)
}

/// The folder that receives the entries of the archive `at` (R-98, A-3).
///
/// True `beside` extracts into `<parent>/<stem>`. False extracts into
/// `<parent>` directly.
pub(crate) fn extract_target_with(at: &Location, beside: bool) -> Location {
    let parent = at.parent().unwrap_or_else(|| at.clone());
    if !beside {
        return parent;
    }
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

/// The rejection text of a command that needs root mode (R-6).
pub(crate) const ELEVATION_DISABLED: &str = "elevation is disabled in config.toml";

/// Build the elevated storage from the run-time config (R-6, R-103).
pub(crate) fn elevated_from_config(config: &RuntimeConfig) -> ElevatedStorage {
    let timeout = (config.elevation_timeout_seconds > 0)
        .then(|| Duration::from_secs(config.elevation_timeout_seconds));
    ElevatedStorage::with_timeout(timeout)
}

#[derive(Clone, Copy, Debug, Default)]
/// Enter the entry under the cursor of the focused pane (R-4, R-36, R-98).
///
/// `Enter` runs the command, and `l` and `Right` run `preview:open` (D-80). A
/// directory enters, an archive file gives an `Extract` plan, and another file
/// goes to the opener rule (D-103). An entry inside an archive opens through a
/// runtime temp file (R-124).
pub struct PaneEnter;

impl Command for PaneEnter {
    command_meta!("pane:enter", "Open", Group::Navigate, &["Enter"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        enter_pane(cx)
    }
}

/// The most symlink hops that an `Enter` follows before a loop (R-9).
const MAX_SYMLINK_HOPS: usize = 16;

/// Follow the symlink chain at `at` through the storage seam (D-3).
///
/// The call answers the kind of the final target. A missing target, a link
/// without a target, or more than 16 hops gives one rejection.
fn symlink_target_kind(cx: &CmdCtx, at: &Location) -> std::result::Result<Kind, Outcome> {
    let missing = || Outcome::rejected("the symlink target is missing or loops");
    let mut current = at.clone();
    let mut hops = 0;
    loop {
        let entry = cx.storage.stat(&current).map_err(|_| missing())?;
        if entry.kind != Kind::Symlink {
            return Ok(entry.kind);
        }
        let Some(link_to) = entry.link_to else {
            return Err(missing());
        };
        hops += 1;
        if hops > MAX_SYMLINK_HOPS {
            return Err(missing());
        }
        current = link_to;
    }
}

/// Open one file entry at `at`, and extract it when it is an archive (R-36, R-98).
fn open_file_entry(cx: &mut CmdCtx, at: Location) -> Outcome {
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

/// Enter the entry under the cursor of the focused pane (R-4, R-36, R-98).
fn enter_pane(cx: &mut CmdCtx) -> Outcome {
    let Some((at, kind)) = cursor_entry(cx.state) else {
        return Outcome::rejected("the pane holds no entry at the cursor");
    };
    if kind == Kind::Dir {
        return move_pane(cx, at);
    }
    if kind == Kind::Symlink {
        let target_kind = match symlink_target_kind(cx, &at) {
            Ok(kind) => kind,
            Err(outcome) => return outcome,
        };
        if target_kind == Kind::Dir {
            return move_pane(cx, at);
        }
    }
    open_file_entry(cx, at)
}

#[derive(Clone, Copy, Debug, Default)]
/// Leave to the parent directory of the focused pane (R-4).
pub struct PaneParent;

impl Command for PaneParent {
    command_meta!("pane:parent", "Parent", Group::Navigate, &["h"]);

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

#[derive(Clone, Copy, Debug, Default)]
/// Turn on root mode for the focused pane (R-103, R-104).
///
/// The command checks the place, and the view sends the `Probe` request on a
/// worker. A zero exit sets the flag (D-112). An archive or a remote pane
/// rejects the command, because the helper is local only.
pub struct PaneElevate;

impl Command for PaneElevate {
    command_meta!(
        "pane:elevate",
        "Elevate the pane",
        Group::View,
        &["Ctrl+w r"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        if !cx.state.config.elevation_enabled {
            return Outcome::rejected(ELEVATION_DISABLED);
        }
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

#[derive(Clone, Copy, Debug, Default)]
/// Turn off root mode for the focused pane (R-103).
pub struct PaneDropElevation;

impl Command for PaneDropElevation {
    command_meta!(
        "pane:drop-elevation",
        "Drop root mode",
        Group::View,
        &["Ctrl+w R"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = cx.state.active_tab_mut().and_then(Tab::focused_mut) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.root = false;
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Close the focused pane and give its space to the other pane (R-16).
pub struct PaneClose;

impl Command for PaneClose {
    command_meta!("pane:close", "Close pane", Group::View, &["Ctrl+w p q"]);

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

#[derive(Clone, Copy, Debug, Default)]
/// Step back in the directory history of the focused pane (R-10).
pub struct PaneHistoryBack;

impl Command for PaneHistoryBack {
    command_meta!("pane:history-back", "Back", Group::Navigate, &["H"]);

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

#[derive(Clone, Copy, Debug, Default)]
/// Step forward in the directory history of the focused pane (R-10).
pub struct PaneHistoryForward;

impl Command for PaneHistoryForward {
    command_meta!("pane:history-forward", "Forward", Group::Navigate, &["L"]);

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

#[derive(Clone, Copy, Debug, Default)]
/// Move the focus one region forward in the walk order (R-13, D-32).
pub struct FocusNext;

impl Command for FocusNext {
    command_meta!("focus:next", "Next region", Group::View, &["Ctrl+w f"]);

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
/// `AppState::focus_order` moves one region, and the walk wraps at each end
/// (A-5). A breadcrumb focus starts its step at the pane that owns it.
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
    let order = cx.state.focus_order();
    let Some(region) = wrapped_region(&order, focus, forward) else {
        return Outcome::rejected("the focus holds no region");
    };
    if let FocusId::Pane(id) = region
        && let Some(tab) = cx.state.active_tab_mut()
        && tab.panes.contains_key(&id)
    {
        tab.focus = id;
    }
    cx.state.focus = region;
    Outcome::Handled
}

/// The region one wrapped horizontal step reaches from `focus`.
fn wrapped_region(order: &[FocusId], focus: FocusId, forward: bool) -> Option<FocusId> {
    if order.is_empty() {
        return None;
    }
    let anchor = region_anchor(order, focus);
    let len = order.len();
    let next = match (anchor, forward) {
        (Some(index), true) => (index + 1) % len,
        (Some(index), false) => (index + len - 1) % len,
        (None, true) => 0,
        (None, false) => len - 1,
    };
    order.get(next).copied()
}

/// The index in `order` that a horizontal step starts from.
fn region_anchor(order: &[FocusId], focus: FocusId) -> Option<usize> {
    match focus {
        FocusId::Sidebar => order.iter().position(|region| *region == FocusId::Sidebar),
        FocusId::Pane(id) | FocusId::Breadcrumb(id) => {
            order.iter().position(|region| *region == FocusId::Pane(id))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the focus to the left region (R-13, D-46).
pub struct FocusLeft;

impl Command for FocusLeft {
    command_meta!(
        "focus:left",
        "Focus left",
        Group::View,
        &["Ctrl+w h", "Ctrl+h"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_region(cx, Crossing::LeftRight, false)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the focus to the right region (R-13, D-46).
pub struct FocusRight;

impl Command for FocusRight {
    command_meta!(
        "focus:right",
        "Focus right",
        Group::View,
        &["Ctrl+w l", "Ctrl+l"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_region(cx, Crossing::LeftRight, true)
    }
}

/// Focus one pane or its breadcrumb line (R-12, A-6).
fn set_pane_focus(cx: &mut CmdCtx, id: PaneId, breadcrumb: bool) -> Outcome {
    let Some(tab) = cx.state.active_tab_mut() else {
        return Outcome::rejected("the pane is gone");
    };
    let pane = if tab.panes.contains_key(&id) {
        id
    } else {
        tab.focus
    };
    tab.focus = pane;
    cx.state.focus = if breadcrumb {
        FocusId::Breadcrumb(pane)
    } else {
        FocusId::Pane(pane)
    };
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Focus the pane above or the breadcrumb line (R-12, R-13, A-6).
///
/// A bottom split pane moves to the top pane first. A top or unsplit pane
/// focuses its breadcrumb line.
pub struct FocusUp;

impl Command for FocusUp {
    command_meta!("focus:up", "Focus up", Group::View, &["Ctrl+w k", "Ctrl+k"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        match cx.state.focus {
            FocusId::Sidebar => step_sidebar_section(cx, -1),
            FocusId::Breadcrumb(_) => Outcome::Handled,
            FocusId::Pane(id) => {
                if let Some(tab) = cx.state.active_tab_mut()
                    && tab.panes.contains_key(&id)
                {
                    tab.focus = id;
                    if tab.focus_step(Crossing::UpDown, false) {
                        let focus = tab.focus;
                        cx.state.focus = FocusId::Pane(focus);
                        return Outcome::Handled;
                    }
                }
                set_pane_focus(cx, id, true)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the focus to the pane below or out of the breadcrumb line (R-12, R-13).
pub struct FocusDown;

impl Command for FocusDown {
    command_meta!(
        "focus:down",
        "Focus down",
        Group::View,
        &["Ctrl+w j", "Ctrl+j"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        match cx.state.focus {
            FocusId::Sidebar => step_sidebar_section(cx, 1),
            FocusId::Breadcrumb(id) => set_pane_focus(cx, id, false),
            FocusId::Pane(_) => step_focus(cx, Crossing::UpDown, true),
        }
    }
}

/// Move the sidebar cursor to the next or previous section.
fn step_sidebar_section(cx: &mut CmdCtx, step: i32) -> Outcome {
    let places = &cx.state.sidebar.places;
    let cursor = cx.state.sidebar.cursor;
    if let Some(next) = crate::sidebar::section_step(places, cursor, step) {
        cx.state.sidebar.cursor = next;
    }
    Outcome::Handled
}

/// Read the directory of one pane of the active tab into its listing.
///
/// A new pane or a new tab starts with an empty listing, so it draws no rows
/// until this call (R-11, R-95).
pub(super) fn read_pane(cx: &mut CmdCtx, id: PaneId) {
    let Some(at) = cx
        .state
        .active_tab()
        .and_then(|tab| tab.panes.get(&id))
        .map(|pane| pane.at.clone())
    else {
        return;
    };
    if is_remote_scheme(&at) {
        read_pane_remote(cx, id);
        return;
    }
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

/// Submit one remote directory read for a tab pane (D-14).
fn read_pane_remote(cx: &mut CmdCtx, id: PaneId) {
    let Some((tab_id, at, generation)) = cx.state.active_tab().and_then(|tab| {
        tab.panes
            .get(&id)
            .map(|pane| (tab.id, pane.at.clone(), pane.listing.generation))
    }) else {
        return;
    };
    let bound = crate::ssh::rebind(cx.state, &at);
    let Scheme::Ssh { session, .. } = &bound.scheme else {
        return;
    };
    let session = *session;
    if bound != at
        && let Some(pane) = cx
            .state
            .active_tab_mut()
            .and_then(|tab| tab.panes.get_mut(&id))
    {
        pane.at = bound.clone();
        pane.listing.at = bound.clone();
    }
    submit_remote_listing(cx, tab_id, id, session, generation, bound);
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

#[derive(Clone, Copy, Debug, Default)]
/// Split the focused pane into two panes side by side (R-11).
pub struct SplitV;

impl Command for SplitV {
    command_meta!(
        "view:split-v",
        "Split vertical",
        Group::View,
        &["Ctrl+w p v"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        // The divider runs down the window, so the two panes sit side by side.
        split_pane(cx, Axis::Horizontal)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Stack the two panes of the focused split (R-11).
pub struct SplitH;

impl Command for SplitH {
    command_meta!(
        "view:split-h",
        "Split horizontal",
        Group::View,
        &["Ctrl+w p s"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        // The divider runs across the window, so the two panes stack.
        split_pane(cx, Axis::Vertical)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Swap the two panes of the tab (R-11).
pub struct PaneSwap;

impl Command for PaneSwap {
    command_meta!("pane:swap", "Swap panes", Group::View, &["Ctrl+w p x"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        match cx.state.active_tab_mut().map(Tab::swap_panes) {
            Some(true) => Outcome::Handled,
            Some(false) => Outcome::rejected("the tab holds one pane"),
            None => Outcome::rejected("the tab is gone"),
        }
    }
}
