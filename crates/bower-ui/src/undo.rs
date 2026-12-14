//! The undo history overlay (R-129, A-24).
//!
//! The panel shows the last 20 journal records, newest first. One row shows
//! the kind, the path, the time, and the state. `Enter` walks the journal to
//! the row under the cursor, so one gesture covers several steps.
//!
//! The panel reads `bower_core::UndoState` only. The journal stays in the task
//! engine and in `bower-fs`. The module holds plain data and pure functions,
//! so a test reads it with no window.

use bower_core::{HISTORY_ROWS, HistoryRow, UndoState};
use bower_fs::undo::{JournalKind, JournalState};

/// The text of the one row of an empty journal (R-129).
pub const EMPTY_ROW: &str = "the journal holds no record";

/// The short name of one journal kind, for a row.
fn kind_label(kind: JournalKind) -> &'static str {
    match kind {
        JournalKind::Trash => "trash",
        JournalKind::Move => "move",
        JournalKind::Copy => "copy",
        JournalKind::Rename => "rename",
        JournalKind::Create => "create",
        JournalKind::Extract => "extract",
        JournalKind::Compress => "compress",
        JournalKind::SetMode => "mode",
        JournalKind::SetOwner => "owner",
        JournalKind::SetTimes => "time",
    }
}

/// The short name of one record state, for a row.
fn state_label(state: JournalState) -> &'static str {
    match state {
        JournalState::Done => "done",
        JournalState::Undone => "undone",
    }
}

/// One drawn row of the history overlay (R-129).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryLine {
    /// The record of the row. The empty row carries the id 0.
    pub id: u64,
    /// The kind, the path, the time, and the state of the row.
    pub text: String,
}

/// The action that `Enter` sends for the row under the cursor (R-129, A-24).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowAction {
    /// True for a redo walk, and false for an undo walk.
    pub redo: bool,
    /// The record that the walk reaches last.
    pub record: u64,
    /// The count of steps on the way to `record`.
    pub steps: usize,
}

/// The undo history panel (R-129).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryPanel {
    /// The rows, from the newest record to the oldest (R-129).
    pub rows: Vec<HistoryRow>,
    /// The row under the cursor.
    pub cursor: usize,
}

impl HistoryPanel {
    /// A panel over `undo`, with the cursor kept inside the rows.
    ///
    /// The list stops at 20 rows. A shorter journal keeps the cursor at its
    /// first row.
    pub fn new(undo: &UndoState, cursor: usize) -> Self {
        let rows = undo.history_rows(HISTORY_ROWS);
        let cursor = cursor.min(rows.len().saturating_sub(1));
        Self { rows, cursor }
    }

    /// The drawn lines. An empty journal gives one empty line (R-129).
    pub fn lines(&self) -> Vec<HistoryLine> {
        if self.rows.is_empty() {
            return vec![HistoryLine {
                id: 0,
                text: EMPTY_ROW.to_string(),
            }];
        }
        self.rows
            .iter()
            .map(|row| HistoryLine {
                id: row.id,
                text: format!(
                    "{} {} {} {}",
                    kind_label(row.kind),
                    row.path,
                    row.time,
                    state_label(row.state)
                ),
            })
            .collect()
    }

    /// The row under the cursor.
    pub fn row(&self) -> Option<&HistoryRow> {
        self.rows.get(self.cursor)
    }

    /// The action of `Enter` on the cursor row (R-129, A-24).
    ///
    /// The rows run from the newest record to the oldest. An undo takes the
    /// newest done record first, so the done rows above the target are the
    /// steps before it. A redo takes the oldest undone record first, so the
    /// undone rows below the target are the steps before it. An empty journal
    /// gives no action.
    pub fn action(&self) -> Option<RowAction> {
        let row = self.row()?;
        let steps = match row.state {
            JournalState::Done => self.rows[..=self.cursor]
                .iter()
                .filter(|row| row.state == JournalState::Done)
                .count(),
            JournalState::Undone => self.rows[self.cursor..]
                .iter()
                .filter(|row| row.state == JournalState::Undone)
                .count(),
        };
        Some(RowAction {
            redo: row.state == JournalState::Undone,
            record: row.id,
            steps,
        })
    }

    /// Move the cursor one row down, and stop at the last row.
    pub fn down(&mut self) {
        self.cursor = (self.cursor + 1).min(self.rows.len().saturating_sub(1));
    }

    /// Move the cursor one row up, and stop at the first row.
    pub fn up(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row with a local path and a fixed time.
    fn row(id: u64, state: JournalState) -> HistoryRow {
        HistoryRow {
            id,
            kind: JournalKind::Trash,
            path: format!("/tmp/item{id}"),
            time: "2024-01-02 03:04".to_string(),
            state,
        }
    }

    /// A panel of the given rows, newest first.
    fn panel(rows: Vec<HistoryRow>) -> HistoryPanel {
        HistoryPanel { rows, cursor: 0 }
    }

    #[test]
    fn an_empty_journal_gives_one_empty_row_and_no_action() {
        let undo = UndoState::default();
        let panel = HistoryPanel::new(&undo, 3);
        assert!(panel.rows.is_empty());
        assert_eq!(panel.cursor, 0, "the cursor stays inside the rows");
        assert!(panel.row().is_none());
        assert_eq!(panel.action(), None);
        let lines = panel.lines();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, EMPTY_ROW);
        let mut moved = panel;
        moved.down();
        moved.up();
        assert_eq!(moved.cursor, 0);
    }

    #[test]
    fn a_row_shows_the_kind_the_path_the_time_and_the_state() {
        let done_panel = panel(vec![row(7, JournalState::Done)]);
        let lines = done_panel.lines();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, 7);
        assert_eq!(lines[0].text, "trash /tmp/item7 2024-01-02 03:04 done");
        let undone = panel(vec![row(7, JournalState::Undone)]);
        assert_eq!(
            undone.lines()[0].text,
            "trash /tmp/item7 2024-01-02 03:04 undone"
        );
    }

    #[test]
    fn a_done_row_undoes_that_record_and_each_done_row_before_it() {
        // The newest record holds the undone state, so the undo walk reaches
        // the older done rows only.
        let mut panel = panel(vec![
            row(4, JournalState::Undone),
            row(3, JournalState::Done),
            row(2, JournalState::Done),
            row(1, JournalState::Done),
        ]);
        panel.cursor = 1;
        let action = panel.action().expect("the done row holds an action");
        assert!(!action.redo, "a done row sends an undo");
        assert_eq!(action.record, 3);
        assert_eq!(action.steps, 1);
        panel.cursor = 3;
        let action = panel.action().expect("the done row holds an action");
        assert!(!action.redo);
        assert_eq!(action.record, 1);
        assert_eq!(action.steps, 3, "each done row above the target is a step");
    }

    #[test]
    fn an_undone_row_redoes_up_to_that_row() {
        let mut panel = panel(vec![
            row(3, JournalState::Undone),
            row(2, JournalState::Undone),
            row(1, JournalState::Done),
        ]);
        let action = panel.action().expect("the undone row holds an action");
        assert!(action.redo, "an undone row sends a redo");
        assert_eq!(action.record, 3);
        assert_eq!(action.steps, 2, "the older undone row comes first");
        panel.cursor = 1;
        let action = panel.action().expect("the undone row holds an action");
        assert_eq!(action.record, 2);
        assert_eq!(action.steps, 1);
    }

    #[test]
    fn the_cursor_stops_at_the_first_and_the_last_row() {
        let mut panel = panel(vec![
            row(3, JournalState::Done),
            row(2, JournalState::Done),
            row(1, JournalState::Done),
        ]);
        panel.down();
        panel.down();
        panel.down();
        assert_eq!(panel.cursor, 2);
        panel.up();
        assert_eq!(panel.cursor, 1);
        panel.up();
        panel.up();
        assert_eq!(panel.cursor, 0);
        assert_eq!(panel.row().map(|row| row.id), Some(3));
    }
}
