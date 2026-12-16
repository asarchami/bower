//! The drop zones: a pane, a place row, a tab chip, and the preview panel
//! (design section 17, R-60 to R-63).
//!
//! Each zone answers with one `ZoneAnswer`. The answer names the target
//! directory and the action of the drop. `plan_for` builds the plan from one
//! answer. This module holds plain data and pure functions, so a view calls it
//! with no gpui context.

use bower_core::{DragAction, DragOrigin, DragSession, DropZone, Plan, plan_of, zone_for};
use bower_shared::{Location, Scheme};

/// The one message of a drop on an archive pane (R-122).
pub const ARCHIVE_DROP_MESSAGE: &str = "not supported inside an archive";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The surface that takes one drop (R-60 to R-63).
pub enum ZoneKind {
    /// The body of one pane (R-60).
    Pane,
    /// One row of the sidebar (R-61).
    Place,
    /// One chip of the tab bar (R-62).
    Tab,
    /// The preview panel (R-63).
    Preview,
}

#[derive(Clone, Debug, PartialEq)]
/// The answer of one drop zone during a drag (R-60 to R-63).
pub struct ZoneAnswer {
    /// The surface that takes the drop.
    pub kind: ZoneKind,
    /// The target directory of the drop.
    pub target: Location,
    /// True when the zone accepts the drop.
    pub accepts: bool,
    /// True when `Ctrl` on the drag-start directory makes a duplicate
    /// (R-189, R-190).
    pub duplicate: bool,
    /// The action of the drop, from the `Shift` key.
    pub action: DragAction,
    /// The one message of a rejected drop that the user must see (R-122).
    pub message: Option<String>,
}

/// The directory that holds the dragged entries.
///
/// A drop on this directory gives a rejected target (design section 17). An
/// entry without a parent gives `None`, and the zone accepts.
fn source_dir(session: &DragSession) -> Option<Location> {
    session.entries.first().and_then(|entry| entry.parent())
}

/// True when one location is inside an archive (R-122).
fn in_archive(at: &Location) -> bool {
    matches!(at.scheme, Scheme::Archive { .. })
}

/// True when one drag starts inside an archive (R-122, D-133).
fn archive_drag(session: &DragSession) -> bool {
    session.entries.iter().any(in_archive)
}

/// The inputs of one drop zone answer (R-148).
struct ZoneRequest<'a> {
    kind: ZoneKind,
    session: &'a DragSession,
    target: &'a Location,
    shift: bool,
}

/// The answer of one zone, with the source directory rule applied (R-64).
///
/// A drop on an archive target is rejected with one message (R-122). A drag
/// from an archive copies out, so the action stays `Copy` (D-133).
fn zone_answer(request: ZoneRequest<'_>) -> ZoneAnswer {
    let ZoneRequest {
        kind,
        session,
        target,
        shift,
    } = request;
    let archive_target = in_archive(target);
    let zone = zone_for(session, target.clone(), source_dir(session).as_ref());
    let mut answer = ZoneAnswer {
        kind,
        target: zone.target,
        accepts: zone.accepts,
        duplicate: false,
        action: DragAction::from_shift(shift),
        message: None,
    };
    if archive_target {
        answer.accepts = false;
        answer.message = Some(ARCHIVE_DROP_MESSAGE.to_string());
    } else if archive_drag(session) {
        answer.action = DragAction::Copy;
    }
    answer
}

/// True when one target is the drag-start directory.
fn is_source_dir(session: &DragSession, target: &Location) -> bool {
    source_dir(session).is_some_and(|dir| dir == *target)
}

/// Apply the `Ctrl` modifier to one zone answer (R-189, D-179, D-185).
///
/// `Ctrl` forces `Copy`. When the target is the drag-start directory, the
/// answer becomes an accepted duplicate. The archive rule and the tab reorder
/// rule still reject. A drop on the source directory without `Ctrl` stays
/// rejected.
pub fn with_ctrl(mut answer: ZoneAnswer, session: &DragSession, ctrl: bool) -> ZoneAnswer {
    if !ctrl {
        return answer;
    }
    answer.action = DragAction::Copy;
    let reorder = answer.kind == ZoneKind::Tab && session.origin == DragOrigin::Tab;
    if !in_archive(&answer.target) && !reorder && is_source_dir(session, &answer.target) {
        answer.accepts = true;
        answer.duplicate = true;
    }
    answer
}

/// The answer of a pane body (R-60).
///
/// The target is the directory of the pane. A drag from a pane over its own
/// directory gives a rejected answer (design section 17).
pub fn pane_zone(session: &DragSession, pane_at: &Location, shift: bool) -> ZoneAnswer {
    zone_answer(ZoneRequest {
        kind: ZoneKind::Pane,
        session,
        target: pane_at,
        shift,
    })
}

/// The answer of one sidebar place row (R-61).
///
/// The target is the place directory. `Shift` at the drop gives a move.
pub fn place_zone(session: &DragSession, place_at: &Location, shift: bool) -> ZoneAnswer {
    zone_answer(ZoneRequest {
        kind: ZoneKind::Place,
        session,
        target: place_at,
        shift,
    })
}

/// The answer of one tab chip (R-62, D-21).
///
/// A drag from a tab chip reorders the tabs, so this zone rejects it and the
/// tab directory is the target. A drag from a pane accepts and lands in the
/// tab directory.
pub fn tab_zone(session: &DragSession, tab_dir: &Location, shift: bool) -> ZoneAnswer {
    let mut answer = zone_answer(ZoneRequest {
        kind: ZoneKind::Tab,
        session,
        target: tab_dir,
        shift,
    });
    if session.origin == DragOrigin::Tab {
        answer.accepts = false;
    }
    answer
}

/// The answer of the preview panel (R-63, D-20).
///
/// The panel is a viewer and not a container, so it forwards the drop to the
/// focused pane. The answer holds the pane target with the `Preview` kind.
pub fn preview_zone(session: &DragSession, focused_pane_at: &Location, shift: bool) -> ZoneAnswer {
    let mut answer = pane_zone(session, focused_pane_at, shift);
    answer.kind = ZoneKind::Preview;
    answer
}

/// Build the plan for one drop (design section 17, section 21).
///
/// A rejected answer gives `None`. The action of the answer sets the plan
/// kind, so a `Shift` drop gives a move plan and a plain drop gives a copy
/// plan (R-60). The plan builder reads the entries, the origin, and the
/// action. It reads no press point, so this call passes a zero point.
pub fn plan_for(session: &DragSession, answer: &ZoneAnswer) -> Option<Plan> {
    if !answer.accepts {
        return None;
    }
    let mut dropped = DragSession::new(session.entries.clone(), session.origin, (0.0, 0.0));
    dropped.set_action(answer.action);
    let zone = DropZone {
        target: answer.target.clone(),
        accepts: true,
    };
    plan_of(&dropped, &zone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_core::PlanKind;

    fn source_drag() -> DragSession {
        let source = Location::new_local("/tmp/source");
        DragSession::new(
            vec![source.join("a.txt"), source.join("b.txt")],
            DragOrigin::Pane,
            (10.0, 10.0),
        )
    }

    #[test]
    fn a_pane_zone_accepts_and_shift_gives_a_move_plan() {
        let drag = source_drag();
        let target = Location::new_local("/tmp/target");
        let answer = pane_zone(&drag, &target, true);
        assert_eq!(answer.kind, ZoneKind::Pane);
        assert_eq!(answer.target, target);
        assert!(answer.accepts);
        assert_eq!(answer.action, DragAction::Move);
        let plan = plan_for(&drag, &answer).expect("a plan for the accepted pane");
        assert_eq!(plan.kind, PlanKind::Move);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].to, target.join("a.txt"));
        assert_eq!(plan.items[1].to, target.join("b.txt"));
    }

    #[test]
    fn a_pane_zone_on_the_source_directory_is_rejected_and_gives_no_plan() {
        let drag = source_drag();
        let source = Location::new_local("/tmp/source");
        let answer = pane_zone(&drag, &source, false);
        assert!(!answer.accepts);
        assert!(!answer.duplicate);
        assert_eq!(answer.target, source);
        assert_eq!(plan_for(&drag, &answer), None);
    }

    #[test]
    fn a_plain_copy_to_another_directory_is_not_a_duplicate() {
        let drag = source_drag();
        let target = Location::new_local("/tmp/target");
        let answer = with_ctrl(pane_zone(&drag, &target, false), &drag, false);
        assert!(answer.accepts);
        assert!(!answer.duplicate);
        assert_eq!(answer.action, DragAction::Copy);
        let plan = plan_for(&drag, &answer).expect("a plain copy plan");
        assert_eq!(plan.kind, PlanKind::Copy);
    }

    #[test]
    fn a_shift_drop_to_another_directory_is_a_move_and_not_a_duplicate() {
        let drag = source_drag();
        let target = Location::new_local("/tmp/target");
        let answer = with_ctrl(pane_zone(&drag, &target, true), &drag, false);
        assert!(answer.accepts);
        assert!(!answer.duplicate);
        assert_eq!(answer.action, DragAction::Move);
        let plan = plan_for(&drag, &answer).expect("a move plan");
        assert_eq!(plan.kind, PlanKind::Move);
    }

    #[test]
    fn ctrl_copies_to_another_directory_and_is_not_a_duplicate() {
        let drag = source_drag();
        let target = Location::new_local("/tmp/target");
        let answer = with_ctrl(pane_zone(&drag, &target, true), &drag, true);
        assert!(answer.accepts);
        assert!(!answer.duplicate);
        assert_eq!(answer.action, DragAction::Copy);
        let plan = plan_for(&drag, &answer).expect("a Ctrl copy plan");
        assert_eq!(plan.kind, PlanKind::Copy);
    }

    #[test]
    fn ctrl_on_the_source_directory_is_an_accepted_duplicate() {
        let drag = source_drag();
        let source = Location::new_local("/tmp/source");
        let plain = pane_zone(&drag, &source, false);
        assert!(!plain.accepts);
        assert!(!plain.duplicate);
        let answer = with_ctrl(plain, &drag, true);
        assert!(answer.accepts);
        assert!(answer.duplicate);
        assert_eq!(answer.action, DragAction::Copy);
        assert_eq!(answer.target, source);
        assert_eq!(answer.message, None);
    }

    #[test]
    fn without_ctrl_the_source_directory_drop_stays_rejected() {
        let drag = source_drag();
        let source = Location::new_local("/tmp/source");
        let answer = with_ctrl(pane_zone(&drag, &source, false), &drag, false);
        assert!(!answer.accepts);
        assert!(!answer.duplicate);
        assert_eq!(plan_for(&drag, &answer), None);
    }

    #[test]
    fn a_place_zone_accepts_and_a_plain_drop_gives_a_copy_plan() {
        let drag = source_drag();
        let place = Location::new_local("/tmp/Downloads");
        let answer = place_zone(&drag, &place, false);
        assert_eq!(answer.kind, ZoneKind::Place);
        assert!(answer.accepts);
        assert_eq!(answer.action, DragAction::Copy);
        assert!(!answer.duplicate);
        let plan = plan_for(&drag, &answer).expect("a plan for the accepted place");
        assert_eq!(plan.kind, PlanKind::Copy);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].to, place.join("a.txt"));
    }

    #[test]
    fn a_tab_zone_from_a_tab_is_rejected_and_a_drag_from_a_pane_accepts() {
        let mut drag = source_drag();
        drag.origin = DragOrigin::Tab;
        let tab_dir = Location::new_local("/tmp/target");
        let from_tab = tab_zone(&drag, &tab_dir, false);
        assert_eq!(from_tab.kind, ZoneKind::Tab);
        assert!(!from_tab.accepts);
        assert_eq!(from_tab.target, tab_dir);
        assert_eq!(plan_for(&drag, &from_tab), None);

        drag.origin = DragOrigin::Pane;
        let from_pane = tab_zone(&drag, &tab_dir, false);
        assert!(from_pane.accepts);
        let plan = plan_for(&drag, &from_pane).expect("a plan for the accepted tab");
        assert_eq!(plan.len(), 2);
    }

    #[test]
    fn archive_drop_on_an_archive_pane_is_rejected_with_one_message() {
        let drag = source_drag();
        let archive = Location::from_parts(
            Scheme::Archive {
                container: "/tmp/a.zip".into(),
            },
            "/inner".into(),
        );
        let answer = pane_zone(&drag, &archive, false);
        assert!(!answer.accepts);
        assert_eq!(answer.message.as_deref(), Some(ARCHIVE_DROP_MESSAGE));
        assert!(
            answer
                .message
                .as_deref()
                .is_some_and(|text| text.contains("archive"))
        );
        assert_eq!(plan_for(&drag, &answer), None);
    }

    #[test]
    fn archive_drag_from_an_archive_copies_out() {
        let archive = Location::from_parts(
            Scheme::Archive {
                container: "/tmp/a.zip".into(),
            },
            "/inner".into(),
        );
        let drag = DragSession::new(vec![archive.join("a.txt")], DragOrigin::Pane, (10.0, 10.0));
        let target = Location::new_local("/tmp/target");
        let answer = pane_zone(&drag, &target, true);
        assert!(answer.accepts);
        assert_eq!(answer.action, DragAction::Copy);
        assert_eq!(answer.message, None);
        let plan = plan_for(&drag, &answer).expect("a copy-out plan");
        assert_eq!(plan.kind, PlanKind::Copy);
        assert_eq!(plan.items[0].from, archive.join("a.txt"));
        assert_eq!(plan.items[0].to, target.join("a.txt"));
    }

    #[test]
    fn a_preview_zone_carries_the_preview_kind_and_targets_the_focused_pane() {
        let drag = source_drag();
        let focused = Location::new_local("/tmp/focused");
        let answer = preview_zone(&drag, &focused, false);
        assert_eq!(answer.kind, ZoneKind::Preview);
        assert_eq!(answer.target, focused);
        let plan = plan_for(&drag, &answer).expect("a plan for the preview drop");
        assert_eq!(plan.items[0].to, focused.join("a.txt"));
    }
}
