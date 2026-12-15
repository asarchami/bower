//! The staged rename form: one row per marked entry with the old name, the
//! new name, and the preview (R-29, design section 21).
//!
//! `file:rename` with a mark set of two entries or more opens the form. `Enter`
//! applies the whole form as one move plan. `Esc` calls `cancel`, and no name
//! changes. The module holds plain data and pure functions, so a test reads it
//! with no gpui call.

use bower_core::{ConflictPolicy, Plan, PlanItem, PlanKind};
use bower_shared::Location;

/// The number of changed paths that the preview shows (design section 21).
pub const PREVIEW_ROWS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
/// One row of the form: the entry, the old name, and the new name.
pub struct RenameRow {
    /// The location of the entry to rename.
    pub from: Location,
    /// The old name of the entry.
    pub old: String,
    /// The new name of the entry.
    pub new: String,
}

impl RenameRow {
    /// The location that the row makes: the parent of `from` and the new name.
    ///
    /// A root location is its own parent, so the join gives a child of the
    /// root.
    pub fn to(&self) -> Location {
        let dir = self.from.parent().unwrap_or_else(|| self.from.clone());
        dir.join(&self.new)
    }

    /// True when the new name is not the old name.
    pub fn changed(&self) -> bool {
        self.new != self.old
    }
}

#[derive(Clone, Debug, PartialEq)]
/// The staged rename form (R-29).
pub struct RenameForm {
    /// The rows of the form, in draw order.
    pub rows: Vec<RenameRow>,
    /// The row under the cursor.
    pub cursor: usize,
}

impl RenameForm {
    /// Build the form from one row for each entry (R-29).
    pub fn new(rows: Vec<RenameRow>) -> Self {
        Self { rows, cursor: 0 }
    }

    /// The first three changed paths of the form, each one as `old -> new`.
    ///
    /// A form with no change gives an empty list.
    pub fn preview(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|row| row.changed())
            .take(PREVIEW_ROWS)
            .map(|row| format!("{} -> {}", row.old, row.new))
            .collect()
    }

    /// One move plan with one item per changed row (R-29).
    ///
    /// The plan holds no task, so the caller submits it after `Enter`. A form
    /// with no change gives `None`.
    pub fn plan(&self) -> Option<Plan> {
        let items: Vec<PlanItem> = self
            .rows
            .iter()
            .filter(|row| row.changed())
            .map(|row| PlanItem {
                from: row.from.clone(),
                to: row.to(),
                policy: ConflictPolicy::Replace,
            })
            .collect();
        if items.is_empty() {
            return None;
        }
        Some(Plan {
            kind: PlanKind::Move,
            items,
            total_bytes: None,
        })
    }

    /// Drop every change, so `plan` gives `None` and `preview` is empty (R-29).
    pub fn cancel(&mut self) {
        for row in &mut self.rows {
            row.new = row.old.clone();
        }
    }

    /// Move the cursor to the next row and wrap at the end.
    pub fn down(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor + 1) % self.rows.len();
    }

    /// Move the cursor to the previous row and wrap at the start.
    pub fn up(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor + self.rows.len() - 1) % self.rows.len();
    }

    /// Set the new name of the row at the cursor. An empty text keeps the old
    /// name.
    pub fn set_new(&mut self, text: &str) {
        let Some(row) = self.rows.get_mut(self.cursor) else {
            return;
        };
        row.new = if text.is_empty() {
            row.old.clone()
        } else {
            text.to_string()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A form of three rows in `/tmp/form`, with the names `a.txt`, `b.txt`,
    /// and `c.txt`.
    fn form() -> RenameForm {
        let dir = Location::new_local("/tmp/form");
        let rows = ["a.txt", "b.txt", "c.txt"]
            .iter()
            .map(|name| RenameRow {
                from: dir.join(name),
                old: (*name).to_string(),
                new: (*name).to_string(),
            })
            .collect();
        RenameForm::new(rows)
    }

    fn names(form: &RenameForm) -> Vec<&str> {
        form.rows.iter().map(|row| row.new.as_str()).collect()
    }

    #[test]
    fn three_rows_apply_as_one_plan_with_three_preview_lines() {
        let mut form = form();
        for text in ["x.txt", "y.txt", "z.txt"] {
            form.set_new(text);
            form.down();
        }
        let plan = form.plan().expect("a plan for three changed rows");
        assert_eq!(plan.kind, PlanKind::Move);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan.total_bytes, None);
        assert_eq!(plan.items[0].to, Location::new_local("/tmp/form/x.txt"));
        assert_eq!(plan.items[1].to, Location::new_local("/tmp/form/y.txt"));
        assert_eq!(plan.items[2].to, Location::new_local("/tmp/form/z.txt"));
        assert!(
            plan.items
                .iter()
                .all(|item| item.policy == ConflictPolicy::Replace)
        );
        assert_eq!(
            form.preview(),
            ["a.txt -> x.txt", "b.txt -> y.txt", "c.txt -> z.txt"]
        );
    }

    #[test]
    fn cancel_changes_no_name() {
        let mut form = form();
        for text in ["x.txt", "y.txt", "z.txt"] {
            form.set_new(text);
            form.down();
        }
        assert!(form.plan().is_some());
        form.cancel();
        assert_eq!(form.plan(), None);
        assert!(form.preview().is_empty());
        assert_eq!(names(&form), ["a.txt", "b.txt", "c.txt"]);
    }

    #[test]
    fn a_row_that_keeps_the_old_name_drops_from_the_plan() {
        let mut form = form();
        form.set_new("x.txt");
        form.down();
        form.set_new("b.txt");
        form.down();
        form.set_new("z.txt");
        let plan = form.plan().expect("a plan for the two changed rows");
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].from, Location::new_local("/tmp/form/a.txt"));
        assert_eq!(plan.items[1].from, Location::new_local("/tmp/form/c.txt"));
        assert_eq!(form.preview(), ["a.txt -> x.txt", "c.txt -> z.txt"]);
    }

    #[test]
    fn set_new_keeps_the_old_name_for_empty_text_and_the_cursor_wraps() {
        let mut form = form();
        form.set_new("x.txt");
        form.set_new("");
        assert_eq!(form.rows[0].new, "a.txt");
        form.down();
        assert_eq!(form.cursor, 1);
        form.up();
        form.up();
        assert_eq!(form.cursor, 2);
        form.down();
        assert_eq!(form.cursor, 0);
        assert_eq!(form.plan(), None);
    }

    #[test]
    fn the_target_of_a_row_holds_the_parent_and_the_new_name() {
        let dir = Location::new_local("/tmp/form");
        let row = RenameRow {
            from: dir.join("a.txt"),
            old: "a.txt".to_string(),
            new: "b.txt".to_string(),
        };
        assert_eq!(row.to(), dir.join("b.txt"));
        assert!(row.changed());
        let same = RenameRow {
            new: "a.txt".to_string(),
            ..row
        };
        assert!(!same.changed());
        assert_eq!(same.to(), dir.join("a.txt"));
    }
}
