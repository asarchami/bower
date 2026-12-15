//! The directory jump history (R-10).
//!
//! The history holds two stacks of locations. A visit records the place that
//! the pane leaves. The back and forward calls move one place at a time.

use bower_shared::Location;

/// The largest number of rows in one stack.
pub const CAP: usize = 64;

#[derive(Clone, Debug, Default)]
/// The jump history of one pane (design section 3.7, R-10).
///
/// `back` holds the older places. `forward` holds the places that the user
/// left with a back jump.
pub struct DirHistory {
    pub back: Vec<Location>,
    pub forward: Vec<Location>,
}

impl DirHistory {
    /// Record a place that the pane leaves.
    ///
    /// The call clears the forward stack and keeps the newest `CAP` rows.
    pub fn visit(&mut self, from: Location) {
        self.back.push(from);
        self.forward.clear();
        let extra = self.back.len().saturating_sub(CAP);
        if extra > 0 {
            self.back.drain(..extra);
        }
    }

    /// Step to the newest place of the back stack.
    ///
    /// The call puts `current` on the forward stack. It returns `None` when
    /// the back stack is empty.
    pub fn back(&mut self, current: Location) -> Option<Location> {
        let target = self.back.pop()?;
        self.forward.push(current);
        Some(target)
    }

    /// Step to the newest place of the forward stack.
    ///
    /// The call puts `current` on the back stack. It returns `None` when the
    /// forward stack is empty.
    pub fn forward(&mut self, current: Location) -> Option<Location> {
        let target = self.forward.pop()?;
        self.back.push(current);
        Some(target)
    }

    /// True when the back stack holds a place.
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// True when the forward stack holds a place.
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Remove every place from both stacks.
    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }

    /// The number of places in the back stack.
    pub fn back_len(&self) -> usize {
        self.back.len()
    }

    /// The number of places in the forward stack.
    pub fn forward_len(&self) -> usize {
        self.forward.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn at(path: &str) -> Location {
        Location::new_local(Path::new(path))
    }

    #[test]
    fn back_then_forward_returns_the_first_location() {
        let mut history = DirHistory::default();
        let first = at("/home/ali");
        let second = at("/home/ali/docs");

        history.visit(first.clone());
        let target = history.back(second.clone());
        assert_eq!(target, Some(first.clone()));
        assert_eq!(history.back_len(), 0);
        assert_eq!(history.forward_len(), 1);

        let target = history.forward(first.clone());
        assert_eq!(target, Some(second));
        assert_eq!(history.back_len(), 1);
        assert_eq!(history.forward_len(), 0);
        assert_eq!(history.back, vec![first]);
    }

    #[test]
    fn a_new_visit_clears_the_forward_stack() {
        let mut history = DirHistory::default();
        history.visit(at("/a"));
        history.visit(at("/a/b"));
        let target = history.back(at("/a/b/c"));
        assert_eq!(target, Some(at("/a/b")));
        assert!(history.can_forward());

        history.visit(at("/a/b/c"));
        assert_eq!(history.forward_len(), 0);
        assert!(!history.can_forward());
    }

    #[test]
    fn the_cap_drops_the_oldest_row() {
        let mut history = DirHistory::default();
        history.visit(at("/first"));
        for index in 0..CAP {
            history.visit(at(&format!("/dir{index}")));
        }

        assert_eq!(history.back_len(), CAP);
        assert_eq!(history.back.first(), Some(&at("/dir0")));
        assert_eq!(history.back.last(), Some(&at(&format!("/dir{}", CAP - 1))));
    }

    #[test]
    fn the_flags_read_true_only_with_a_row() {
        let mut history = DirHistory::default();
        assert!(!history.can_back());
        assert!(!history.can_forward());

        history.visit(at("/a"));
        assert!(history.can_back());
        assert!(!history.can_forward());

        let target = history.back(at("/a/b"));
        assert_eq!(target, Some(at("/a")));
        assert!(!history.can_back());
        assert!(history.can_forward());

        history.clear();
        assert!(!history.can_back());
        assert!(!history.can_forward());
        assert_eq!(history.back_len(), 0);
        assert_eq!(history.forward_len(), 0);
    }
}
