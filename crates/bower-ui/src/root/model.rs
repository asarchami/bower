//! Pure state helpers, pane headers, and row sources.

use bower_config::LineMode;
use bower_core::command::PaletteContext;
use bower_core::{AppState, Axis, Node, Pane, SshState, Tab};
use bower_shared::{Location, PaneId, Scheme};

use crate::pane::{ClipFlag, RowInput, RowSource};

/// The marker text in the header of a root-mode pane (R-103).
pub const ROOT_MARKER: &str = "root";

/// The status text of an SSH session that starts (R-3, R-15).
pub const CONNECTING_LABEL: &str = "Connecting";

/// The status text of an SSH session that closed (R-15).
pub const CONNECTION_LOST_LABEL: &str = "Connection lost";

/// The label of the Retry button of a lost SSH pane (R-15).
pub const RETRY_LABEL: &str = "Retry";

/// Build the row source of one pane (R-4, R-9, R-126).
///
/// The helper reads the marks, the register, and the folder sizes from the
/// state. The boot rows and the drawn list show the same rows.
pub(super) fn row_source(state: &AppState, pane: &Pane, linemode: LineMode) -> RowSource {
    RowSource::new(RowInput {
        pane,
        linemode,
        marked: marked_rows(state, pane),
        sizes: state.dir_sizes.clone(),
        at: pane.at.clone(),
    })
    .with_clip(clip_rows(state, pane))
    .with_trash_meta(state.trash_meta.clone())
}

/// The row text of the focused pane of the active tab (design section 5).
///
/// The helper reads the state only, so a test proves the row set with no
/// window.
pub fn boot_rows(state: &AppState) -> Vec<String> {
    let Some(pane) = focus_pane(state) else {
        return Vec::new();
    };
    let rows = row_source(state, pane, LineMode::Name);
    (0..rows.count()).map(|index| rows.label(index)).collect()
}

/// The mark flag of each row of one pane (R-25).
pub(super) fn marked_rows(state: &AppState, pane: &Pane) -> Vec<bool> {
    pane.listing
        .entries
        .iter()
        .map(|entry| state.marks.contains(&pane.at.join(&entry.name)))
        .collect()
}

/// The cut or copy flag of each row of one pane (R-109).
///
/// A row that the register holds shows its flag. Another row shows none.
pub(super) fn clip_rows(state: &AppState, pane: &Pane) -> Vec<Option<ClipFlag>> {
    if state.register.is_empty() {
        return Vec::new();
    }
    let flag = if state.register.cut {
        ClipFlag::Cut
    } else {
        ClipFlag::Copy
    };
    pane.listing
        .entries
        .iter()
        .map(|entry| {
            let at = pane.at.join(&entry.name);
            state.register.items.contains(&at).then_some(flag)
        })
        .collect()
}

/// The focused pane of the active tab.
pub(super) fn focus_pane(state: &AppState) -> Option<&Pane> {
    state.active_tab().and_then(Tab::focused)
}

/// The focused pane of the active tab, for a write.
pub(super) fn focus_pane_mut(state: &mut AppState) -> Option<&mut Pane> {
    state.active_tab_mut().and_then(Tab::focused_mut)
}

/// The palette context of the focused pane (R-132).
///
/// The scheme class of the focused pane picks the available rows.
pub(super) fn palette_context_of(state: &AppState) -> PaletteContext {
    focus_pane(state).map_or(PaletteContext::local(), |pane| {
        PaletteContext::of_location(&pane.at)
    })
}

/// The leaf of the active tab that the focus does not hold (R-11).
///
/// A tab with one pane answers `None`.
pub(super) fn other_leaf(tab: &Tab, focus: PaneId) -> Option<PaneId> {
    tab.root.leaves().into_iter().find(|id| *id != focus)
}

#[cfg(test)]
/// The draw order of the two panes, from the tab tree (R-93).
///
/// The test of a swap reads it. The view reads the tree directly.
pub(super) fn draw_order(state: &AppState) -> Option<(PaneId, PaneId)> {
    match state.active_tab()?.root.leaves().as_slice() {
        [first, second] => Some((*first, *second)),
        _ => None,
    }
}

/// The axis and the ratio of the open split (R-11).
///
/// A tab with one pane answers `None`, and the main column draws one list.
pub(super) fn split_plan(state: &AppState) -> Option<(Axis, f32)> {
    match &state.active_tab()?.root {
        Node::Split { axis, ratio, .. } => Some((*axis, *ratio)),
        Node::Leaf(_) => None,
    }
}

/// The facts that the drawn list depends on: the active tab index, the
/// focused pane id, and the cursor (design section 5, R-4).
///
/// A change of this triple, or of the row count, marks the list stale.
pub fn revision_of(state: &AppState) -> (usize, usize, usize) {
    match focus_pane(state) {
        Some(pane) => (state.active, pane.id.0 as usize, pane.cursor),
        None => (state.active, usize::MAX, 0),
    }
}

/// The row count of the focused pane of the active tab.
pub(super) fn row_count(state: &AppState) -> usize {
    focus_pane(state).map_or(0, |pane| pane.listing.entries.len())
}

/// The header text of one pane (R-125).
///
/// An archive pane shows the display form of the pane location, so the header
/// holds the archive name and the path inside the archive. A remote pane shows
/// its destination and path. A local pane has no header.
pub fn pane_header(at: &Location) -> Option<String> {
    match at.scheme {
        Scheme::Archive { .. } | Scheme::Ssh { .. } => Some(at.to_string()),
        _ => None,
    }
}

/// The header text of one pane, with the root-mode marker (R-103).
///
/// The marker joins the archive header when the pane holds both states.
pub fn pane_header_text(at: Option<&Location>, root: bool) -> Option<String> {
    let archive = at.and_then(pane_header);
    match (archive, root) {
        (Some(text), true) => Some(format!("{text}  {ROOT_MARKER}")),
        (Some(text), false) => Some(text),
        (None, true) => Some(ROOT_MARKER.to_string()),
        (None, false) => None,
    }
}

/// The status text of one SSH session state (R-15).
pub fn ssh_state_label(state: &SshState) -> Option<&'static str> {
    match state {
        SshState::Connecting => Some(CONNECTING_LABEL),
        SshState::Disconnected | SshState::Failed(_) => Some(CONNECTION_LOST_LABEL),
        SshState::Ready => None,
    }
}

/// True when the SSH state shows the lost pane and its Retry button (R-15).
pub fn ssh_retry_state(state: &SshState) -> bool {
    matches!(state, SshState::Disconnected | SshState::Failed(_))
}

/// The pane header line with an optional root marker and SSH state (R-15,
/// R-103, R-125).
pub fn pane_header_line(at: &Location, root: bool, ssh: Option<&SshState>) -> Option<String> {
    let base = pane_header_text(Some(at), root)?;
    match ssh.and_then(ssh_state_label) {
        Some(label) => Some(format!("{base}  {label}")),
        None => Some(base),
    }
}

/// One pane by its id, across every tab.
pub(super) fn pane_mut_by_id(state: &mut AppState, id: PaneId) -> Option<&mut Pane> {
    state
        .tabs
        .iter_mut()
        .flat_map(|tab| tab.panes.values_mut())
        .find(|pane| pane.id == id)
}
