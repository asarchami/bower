//! Cursor, pane, focus, split, swap, and root commands.

use std::path::Path;

use bower_shared::{Kind, Location, Scheme};

use crate::FocusId;
use crate::layout::{Axis, Crossing, Tab};
use crate::opener::{self, OpenAction};
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
use crate::preview::{self};
use crate::process::{ProcessSpec, SpawnMode};
use crate::state::AppState;
use crate::task::Priority;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

// The navigation commands of wave 9. The catalog holds the same chords, so a
// reset writes the design text (R-48, D-38).

/// One cursor move inside the focused pane (R-3).
#[derive(Clone, Copy, Debug)]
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
pub(super) fn read_pane(cx: &mut CmdCtx, id: bower_shared::PaneId) {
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
