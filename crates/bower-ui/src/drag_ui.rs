//! The plain drag state for pointer drags (design sections 11 to 14, R-186 to
//! R-191).
//!
//! The module holds the drag session, the press pane, the pointer, the target
//! and the spring-load timer. It holds no gpui context and no file call, so a
//! test runs the drag rules with no window.

use std::time::{Duration, Instant};

use bower_core::{DragAction, DragOrigin, DragSession};
use bower_shared::{Location, PaneId};

/// The time that a directory hover waits before spring-load opens it (R-187).
pub const SPRING_LOAD_DELAY: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The modifier keys at the pointer (R-188, R-189).
pub struct DragMods {
    /// True when Shift is down.
    pub shift: bool,
    /// True when Ctrl is down.
    pub ctrl: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The directory under the pointer that can spring-load (R-187).
pub struct DragHover {
    /// The target directory of the hover.
    pub target: Location,
}

impl DragHover {
    /// Hold one hovered directory.
    pub fn directory(target: Location) -> Self {
        Self { target }
    }
}

/// The plain state of one pointer drag (D-177).
pub struct DragUi {
    /// The session that holds the dragged entries and the action.
    pub session: DragSession,
    /// The pane that holds the press row.
    pub press_pane: PaneId,
    /// The pane directory at the press. A cancel restores it (D-181).
    pub original: Location,
    /// The last pointer position.
    pub pointer: (f32, f32),
    /// The directory under the pointer that can spring-load.
    pub hover: Option<DragHover>,
    /// The time when the current hover started.
    pub hovered_at: Option<Instant>,
    /// The modifier keys at the pointer.
    pub mods: DragMods,
    /// True when the current hover opened its directory.
    pub spring_opened: bool,
}

impl DragUi {
    /// Hold a possible drag at a left press on one pane row (R-186).
    ///
    /// A marked press row takes the full mark set. An unmarked press row
    /// takes only the press row (A-76).
    pub fn start(
        press_pane: PaneId,
        press_dir: Location,
        press_row: Location,
        marked: &[Location],
        at: (f32, f32),
        mods: DragMods,
    ) -> Self {
        let entries = if marked.contains(&press_row) {
            marked.to_vec()
        } else {
            vec![press_row]
        };
        Self {
            session: DragSession::new(entries, DragOrigin::Pane, at),
            press_pane,
            original: press_dir,
            pointer: at,
            hover: None,
            hovered_at: None,
            mods,
            spring_opened: false,
        }
    }

    /// Record a pointer move and start the session after `START_PX` (R-186).
    ///
    /// The answer is true when this move starts the drag.
    pub fn moved(&mut self, at: (f32, f32)) -> bool {
        self.pointer = at;
        self.session.moved_to(at)
    }

    /// Record the modifier keys from the pointer event (R-188, R-189).
    pub fn set_mods(&mut self, mods: DragMods) {
        self.mods = mods;
    }

    /// Record the hovered directory or clear the hover (R-187).
    ///
    /// A new directory starts the timer. The same directory keeps the timer.
    /// `None` clears the timer.
    pub fn set_hover(&mut self, hover: Option<DragHover>, now: Instant) {
        match hover {
            None => {
                self.hover = None;
                self.hovered_at = None;
                self.spring_opened = false;
            }
            Some(next) if self.hover.as_ref() == Some(&next) => {}
            Some(next) => {
                self.hover = Some(next);
                self.hovered_at = Some(now);
                self.spring_opened = false;
            }
        }
    }

    /// True when the hover timer passed `SPRING_LOAD_DELAY` (R-187, N-38).
    ///
    /// A hover that opened its directory gives false until a new hover starts.
    pub fn spring_due(&self, now: Instant) -> bool {
        if self.spring_opened || self.hover.is_none() {
            return false;
        }
        let Some(start) = self.hovered_at else {
            return false;
        };
        now.saturating_duration_since(start) >= SPRING_LOAD_DELAY
    }

    /// Record an open of the hovered directory (R-187).
    ///
    /// The original pane directory stays the same for a deeper hover.
    pub fn nested_open(&mut self) {
        self.spring_opened = true;
    }

    /// Cancel the drag (R-187).
    ///
    /// The original directory stays in the state for the caller to restore.
    pub fn cancel(&mut self) {
        self.session.cancel();
        self.hover = None;
        self.hovered_at = None;
        self.spring_opened = false;
    }

    /// The action of the drop. Ctrl wins over Shift (R-188, R-189, D-180).
    pub fn effective_action(&self) -> DragAction {
        if self.mods.ctrl {
            DragAction::Copy
        } else {
            DragAction::from_shift(self.mods.shift)
        }
    }

    /// True when a Ctrl drop target duplicates into the press directory
    /// (R-189, D-185).
    pub fn duplicate(&self, target: &Location) -> bool {
        self.mods.ctrl && target == &self.original
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_MODS: DragMods = DragMods {
        shift: false,
        ctrl: false,
    };

    fn at(path: &str) -> Location {
        Location::new_local(path)
    }

    fn drag_at(path: &str, mods: DragMods) -> DragUi {
        DragUi::start(
            PaneId(1),
            at(path),
            at(path).join("a.txt"),
            &[],
            (10.0, 10.0),
            mods,
        )
    }

    #[test]
    fn a_short_move_holds_the_drag_and_a_long_move_starts_it() {
        let mut drag = drag_at("/src", NO_MODS);
        assert!(!drag.moved((12.0, 12.0)));
        assert_eq!(drag.pointer, (12.0, 12.0));
        assert!(!drag.session.started());
        assert!(drag.moved((20.0, 20.0)));
        assert_eq!(drag.pointer, (20.0, 20.0));
        assert!(drag.session.started());
    }

    #[test]
    fn a_marked_press_row_takes_the_full_mark_set() {
        let marked = vec![at("/src/a.txt"), at("/src/b.txt")];
        let drag = DragUi::start(
            PaneId(2),
            at("/src"),
            at("/src/b.txt"),
            &marked,
            (10.0, 10.0),
            NO_MODS,
        );
        assert_eq!(drag.session.entries, marked);
        assert_eq!(drag.press_pane, PaneId(2));
        assert_eq!(drag.original, at("/src"));
        assert!(!drag.session.started());
    }

    #[test]
    fn an_unmarked_press_row_takes_only_that_row() {
        let marked = vec![at("/src/b.txt")];
        let drag = DragUi::start(
            PaneId(1),
            at("/src"),
            at("/src/a.txt"),
            &marked,
            (10.0, 10.0),
            NO_MODS,
        );
        assert_eq!(drag.session.entries, vec![at("/src/a.txt")]);
    }

    #[test]
    fn a_ctrl_press_without_a_move_does_not_start_a_drag() {
        let mods = DragMods {
            shift: false,
            ctrl: true,
        };
        let mut drag = drag_at("/src", mods);
        assert!(!drag.moved((11.0, 11.0)));
        assert!(!drag.session.started());
        assert_eq!(drag.effective_action(), DragAction::Copy);
    }

    #[test]
    fn a_ctrl_move_past_the_threshold_starts_a_copy_drag() {
        let mods = DragMods {
            shift: false,
            ctrl: true,
        };
        let mut drag = drag_at("/src", mods);
        assert!(drag.moved((20.0, 20.0)));
        assert!(drag.session.started());
        assert_eq!(drag.effective_action(), DragAction::Copy);
    }

    #[test]
    fn a_shift_drag_moves_and_does_not_duplicate() {
        let mods = DragMods {
            shift: true,
            ctrl: false,
        };
        let mut drag = drag_at("/src", mods);
        assert!(drag.moved((20.0, 20.0)));
        assert_eq!(drag.effective_action(), DragAction::Move);
        assert!(!drag.duplicate(&at("/src")));
        assert!(!drag.duplicate(&at("/dst")));
    }

    #[test]
    fn ctrl_wins_over_shift_and_duplicates_on_the_press_directory() {
        let mods = DragMods {
            shift: true,
            ctrl: true,
        };
        let mut drag = drag_at("/src", mods);
        assert!(drag.moved((20.0, 20.0)));
        assert_eq!(drag.effective_action(), DragAction::Copy);
        assert!(drag.duplicate(&at("/src")));
        assert!(!drag.duplicate(&at("/dst")));
    }

    #[test]
    fn a_plain_drop_on_the_press_directory_is_not_a_duplicate() {
        let drag = drag_at("/src", NO_MODS);
        assert!(!drag.duplicate(&at("/src")));
    }

    #[test]
    fn set_mods_updates_the_action_and_duplicate() {
        let mut drag = drag_at("/src", NO_MODS);
        drag.set_mods(DragMods {
            shift: true,
            ctrl: false,
        });
        assert_eq!(drag.effective_action(), DragAction::Move);
        drag.set_mods(DragMods {
            shift: true,
            ctrl: true,
        });
        assert_eq!(drag.effective_action(), DragAction::Copy);
        assert!(drag.duplicate(&at("/src")));
    }

    #[test]
    fn a_directory_hover_opens_after_six_hundred_milliseconds() {
        let mut drag = drag_at("/src", NO_MODS);
        let start = Instant::now();
        drag.set_hover(Some(DragHover::directory(at("/src/deep"))), start);
        assert!(!drag.spring_due(start + Duration::from_millis(599)));
        assert!(drag.spring_due(start + SPRING_LOAD_DELAY));
        drag.set_hover(
            Some(DragHover::directory(at("/src/deep"))),
            start + Duration::from_millis(100),
        );
        assert!(drag.spring_due(start + SPRING_LOAD_DELAY));
    }

    #[test]
    fn a_nested_hover_keeps_the_original_directory() {
        let mut drag = drag_at("/src", NO_MODS);
        assert!(drag.moved((20.0, 20.0)));
        let start = Instant::now();
        drag.set_hover(Some(DragHover::directory(at("/src/deep"))), start);
        assert!(drag.spring_due(start + SPRING_LOAD_DELAY));
        drag.nested_open();
        assert_eq!(drag.original, at("/src"));
        assert!(drag.spring_opened);
        assert!(drag.session.started());
        assert!(!drag.spring_due(start + SPRING_LOAD_DELAY * 2));

        let next = start + SPRING_LOAD_DELAY * 2;
        drag.set_hover(Some(DragHover::directory(at("/src/deep/deeper"))), next);
        assert!(!drag.spring_due(next + Duration::from_millis(599)));
        assert!(drag.spring_due(next + SPRING_LOAD_DELAY));
        drag.nested_open();
        assert_eq!(drag.original, at("/src"));
        assert_eq!(drag.session.entries, vec![at("/src/a.txt")]);
    }

    #[test]
    fn a_move_off_the_directory_clears_the_timer() {
        let mut drag = drag_at("/src", NO_MODS);
        let start = Instant::now();
        drag.set_hover(Some(DragHover::directory(at("/dst"))), start);
        assert!(drag.spring_due(start + SPRING_LOAD_DELAY));
        drag.set_hover(None, start + Duration::from_millis(300));
        assert_eq!(drag.hover, None);
        assert_eq!(drag.hovered_at, None);
        assert!(!drag.spring_due(start + Duration::from_millis(1000)));

        let again = start + Duration::from_millis(1000);
        drag.set_hover(Some(DragHover::directory(at("/dst"))), again);
        assert!(!drag.spring_due(again + Duration::from_millis(599)));
        assert!(drag.spring_due(again + SPRING_LOAD_DELAY));
    }

    #[test]
    fn cancel_clears_the_drag_and_keeps_the_original_directory() {
        let mods = DragMods {
            shift: false,
            ctrl: true,
        };
        let mut drag = drag_at("/src", mods);
        assert!(drag.moved((20.0, 20.0)));
        drag.set_hover(Some(DragHover::directory(at("/src/deep"))), Instant::now());
        drag.cancel();
        assert!(!drag.session.started());
        assert!(drag.session.entries.is_empty());
        assert_eq!(drag.hover, None);
        assert_eq!(drag.hovered_at, None);
        assert!(!drag.spring_opened);
        assert_eq!(drag.original, at("/src"));
        assert!(!drag.spring_due(Instant::now() + SPRING_LOAD_DELAY));
    }
}
