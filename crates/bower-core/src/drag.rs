//! The drag session and the answer of one drop target (design section 17,
//! R-59 to R-65).
//!
//! One `DragSession` holds the entries, the origin, and the action. A press and
//! a move of `START_PX` start the session (R-59). The modifier at the drop sets
//! the action (R-60, D-18). Each target answers `DropZone { target, accepts }`
//! during the drag (R-64). A drop builds a plan and the task engine runs the
//! plan (D-5). This module holds no file system call and no view code.

use bower_shared::Location;

use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};

/// The move in pixels that starts a drag (R-59).
pub const START_PX: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The operation that a drop runs (R-60, D-18).
///
/// A plain drop copies. `Shift` at the drop moves.
pub enum DragAction {
    #[default]
    Copy,
    Move,
}

impl DragAction {
    /// The action for the modifier at the drop (R-60).
    ///
    /// A shift gives `Move`. No shift gives `Copy`.
    pub fn from_shift(shift: bool) -> Self {
        if shift {
            DragAction::Move
        } else {
            DragAction::Copy
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The region that starts the drag (D-21).
pub enum DragOrigin {
    /// A pane row.
    Pane,
    /// A sidebar place row.
    Place,
    /// A tab chip.
    Tab,
}

/// One drag from the press to the drop (design section 17).
pub struct DragSession {
    pub entries: Vec<Location>,
    pub origin: DragOrigin,
    pub action: DragAction,
    start: (f32, f32),
    started: bool,
}

impl DragSession {
    /// Hold a possible drag at the press point.
    ///
    /// The session starts only after a move of `START_PX` (R-59).
    pub fn new(entries: Vec<Location>, origin: DragOrigin, at: (f32, f32)) -> Self {
        Self {
            entries,
            origin,
            action: DragAction::default(),
            start: at,
            started: false,
        }
    }

    /// Record the pointer position (R-59).
    ///
    /// The answer is true when this move starts the session. A move below
    /// `START_PX` from the press point gives false.
    pub fn moved_to(&mut self, at: (f32, f32)) -> bool {
        if self.started {
            return false;
        }
        let distance = (at.0 - self.start.0).hypot(at.1 - self.start.1);
        if distance < START_PX {
            return false;
        }
        self.started = true;
        true
    }

    /// The state of the session. A started session reads true.
    pub fn started(&self) -> bool {
        self.started
    }

    /// Set the action from the modifier at the drop (R-60).
    pub fn set_action(&mut self, action: DragAction) {
        self.action = action;
    }

    /// Cancel the session before the drop (R-65).
    ///
    /// The session drops the entries and clears the started flag.
    pub fn cancel(&mut self) {
        self.entries.clear();
        self.started = false;
    }
}

#[derive(Clone, Debug, PartialEq)]
/// The answer of one target under the pointer (R-64).
pub struct DropZone {
    pub target: Location,
    pub accepts: bool,
}

/// The answer of one target during a drag (R-64).
///
/// A target inside the source directory gives `accepts: false` (R-41). The
/// rule rejects the source directory itself too (design section 17).
///
/// The session names the drag that asks for the answer. The rejection reads the
/// source directory only, so the drop zones of W7-T2 pass their session through
/// this seam.
pub fn zone_for(
    session: &DragSession,
    target: Location,
    source_dir: Option<&Location>,
) -> DropZone {
    let source_target =
        source_dir.is_some_and(|dir| dir.scheme == target.scheme && target.path == dir.path);
    let entry_contains_target = session.entries.iter().any(|entry| {
        entry.scheme == target.scheme && target.path.starts_with(entry.path.as_path())
    });
    DropZone {
        target,
        accepts: !(source_target || entry_contains_target),
    }
}

/// Build the plan for one drop (design section 17, section 21).
///
/// A rejected zone gives `None`. The action picks `PlanKind::Copy` or
/// `PlanKind::Move`. Each entry goes to the target joined with its own name.
/// The policy is `ConflictPolicy::Ask`, so the caller asks once for the whole
/// plan (R-27).
pub fn plan_of(session: &DragSession, zone: &DropZone) -> Option<Plan> {
    if !zone.accepts {
        return None;
    }
    let kind = match session.action {
        DragAction::Copy => PlanKind::Copy,
        DragAction::Move => PlanKind::Move,
    };
    let items = session
        .entries
        .iter()
        .filter_map(|from| {
            let name = from.file_name()?;
            Some(PlanItem {
                from: from.clone(),
                to: zone.target.join(name),
                policy: ConflictPolicy::Ask,
            })
        })
        .collect();
    Some(Plan {
        kind,
        items,
        total_bytes: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> Location {
        Location::new_local("/src").join(name)
    }

    fn session(entries: Vec<Location>) -> DragSession {
        DragSession::new(entries, DragOrigin::Pane, (10.0, 10.0))
    }

    #[test]
    fn a_short_move_keeps_the_session_and_a_long_move_starts_it() {
        let mut drag = session(vec![entry("a.txt")]);
        assert!(!drag.moved_to((12.0, 12.0)));
        assert!(!drag.started());
        assert!(drag.moved_to((20.0, 20.0)));
        assert!(drag.started());
    }

    #[test]
    fn a_later_move_gives_false() {
        let mut drag = session(vec![entry("a.txt")]);
        assert!(drag.moved_to((20.0, 20.0)));
        assert!(!drag.moved_to((40.0, 40.0)));
        assert!(drag.started());
    }

    #[test]
    fn two_entries_with_a_copy_action_build_two_items() {
        let drag = session(vec![entry("a.txt"), entry("b.txt")]);
        let source = Location::new_local("/src");
        let zone = zone_for(&drag, Location::new_local("/dst"), Some(&source));
        assert!(zone.accepts);
        let plan = plan_of(&drag, &zone).expect("a plan for the accepted zone");
        assert_eq!(plan.kind, PlanKind::Copy);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].to, Location::new_local("/dst/a.txt"));
        assert_eq!(plan.items[1].to, Location::new_local("/dst/b.txt"));
        assert_eq!(plan.items[0].policy, ConflictPolicy::Ask);
        assert_eq!(plan.total_bytes, None);
    }

    #[test]
    fn from_shift_true_gives_move() {
        assert_eq!(DragAction::from_shift(true), DragAction::Move);
        assert_eq!(DragAction::from_shift(false), DragAction::Copy);
        assert_eq!(DragAction::default(), DragAction::Copy);
    }

    #[test]
    fn the_plan_kind_follows_the_action() {
        let mut drag = session(vec![entry("a.txt")]);
        drag.set_action(DragAction::from_shift(true));
        let zone = zone_for(&drag, Location::new_local("/dst"), None);
        let plan = plan_of(&drag, &zone).expect("a plan for the accepted zone");
        assert_eq!(plan.kind, PlanKind::Move);
    }

    #[test]
    fn a_target_equal_to_the_source_directory_is_rejected() {
        let drag = session(vec![entry("a.txt")]);
        let source = Location::new_local("/src");
        let zone = zone_for(&drag, Location::new_local("/src"), Some(&source));
        assert!(!zone.accepts);
        assert_eq!(zone.target, source);
        assert_eq!(plan_of(&drag, &zone), None);
    }

    #[test]
    fn a_directory_target_inside_a_dragged_directory_is_rejected_and_a_sibling_is_accepted() {
        let drag = session(vec![Location::new_local("/src/sub")]);
        let source = Location::new_local("/src");
        let inside = zone_for(&drag, Location::new_local("/src/sub/deep"), Some(&source));
        assert!(!inside.accepts);
        let sibling = zone_for(&drag, Location::new_local("/src/other"), Some(&source));
        assert!(sibling.accepts);
    }

    #[test]
    fn a_file_can_drop_into_a_child_directory_of_its_parent() {
        let drag = session(vec![entry("a.txt")]);
        let source = Location::new_local("/src");
        let child = zone_for(&drag, Location::new_local("/src/sub"), Some(&source));
        assert!(child.accepts);
    }

    #[test]
    fn cancel_drops_the_entries() {
        let mut drag = session(vec![entry("a.txt")]);
        assert!(drag.moved_to((20.0, 20.0)));
        drag.cancel();
        assert!(!drag.started());
        assert!(drag.entries.is_empty());
    }
}

use crate::{CmdCtx, Command, CommandId, Group, Outcome};

#[derive(Clone, Copy, Debug, Default)]
/// Cancel one drag before the drop (R-65).
///
/// The view calls `NativeDrag::cancel` on the same `Esc` key, because a
/// command cannot reach the ui session. The command keeps the id in the
/// registry (D-29).
pub struct DragCancel;

impl Command for DragCancel {
    fn id(&self) -> CommandId {
        CommandId("drag:cancel")
    }

    fn title(&self) -> &'static str {
        "Cancel the drag"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Esc"]
    }

    fn run(&self, _cx: &mut CmdCtx) -> Outcome {
        Outcome::Handled
    }
}

#[cfg(test)]
mod command_tests {
    use super::{Command, DragCancel, Group};

    #[test]
    fn the_drag_cancel_command_holds_its_id_group_and_chord() {
        let command = DragCancel;
        assert_eq!(command.id().as_str(), "drag:cancel");
        assert_eq!(command.title(), "Cancel the drag");
        assert_eq!(command.group(), Group::File);
        assert_eq!(command.default_keys(), &["Esc"][..]);
    }
}
