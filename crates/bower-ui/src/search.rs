//! The recursive result list (design section 22).
//!
//! The list holds plain data and pure functions. It runs no file system call
//! and it starts no thread. The caller sends rows as the engine streams them.
//! `pane:enter` on a row clears the list, so the search closes.

use bower_shared::Location;

/// The row cap of the list (design section 22).
pub const MAX_ROWS: usize = 100_000;

#[derive(Clone, Debug, PartialEq)]
/// One drawn row of the result list.
///
/// The row carries the full location, the name, and the parent directory as
/// text. `is_dir` comes from the caller, because a path alone tells no kind.
pub struct ResultRow {
    /// The full location of the entry.
    pub at: Location,
    /// The name text of the entry.
    pub name: String,
    /// The parent directory text of the entry.
    pub dir: String,
    /// True when the entry is a directory.
    pub is_dir: bool,
}

/// Build one row from a location and its kind.
///
/// A row at the root takes the path text for both the name and the directory.
pub fn row_of(at: &Location, is_dir: bool) -> ResultRow {
    let name = match at.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => at.to_string(),
    };
    let dir = match at.parent() {
        Some(parent) => parent.to_string(),
        None => at.to_string(),
    };
    ResultRow {
        at: at.clone(),
        name,
        dir,
        is_dir,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
/// The state of one recursive result list.
pub struct ResultList {
    /// The rows of the result list, in arrival order.
    pub rows: Vec<ResultRow>,
    /// The row under the cursor.
    pub cursor: usize,
    /// True when the search task ends.
    pub done: bool,
    /// True when the list reached `MAX_ROWS`.
    pub truncated: bool,
}

impl ResultList {
    /// Build an empty result list (design section 22).
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one batch of rows.
    ///
    /// A batch that makes the count reach `MAX_ROWS` sets `truncated`, and the
    /// list keeps the rows that arrived (design section 22).
    pub fn push_batch(&mut self, rows: impl IntoIterator<Item = (Location, bool)>) {
        for (at, is_dir) in rows {
            if self.rows.len() >= MAX_ROWS {
                self.truncated = true;
                return;
            }
            self.rows.push(row_of(&at, is_dir));
        }
    }

    /// Mark the stream as complete.
    pub fn finish(&mut self) {
        self.done = true;
    }

    /// Drop the rows and reset the flags and the cursor.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.cursor = 0;
        self.done = false;
        self.truncated = false;
    }

    /// The row under the cursor.
    pub fn selected(&self) -> Option<&ResultRow> {
        self.rows.get(self.cursor)
    }

    /// Move the cursor down one row and wrap at the end.
    pub fn down(&mut self) {
        let len = self.rows.len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = (self.cursor + 1) % len;
    }

    /// Move the cursor up one row and wrap at the start.
    pub fn up(&mut self) {
        let len = self.rows.len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = if self.cursor == 0 {
            len - 1
        } else {
            self.cursor - 1
        };
    }

    /// The `pane:enter` step on the row under the cursor.
    ///
    /// A directory row answers its own location. A file row answers the parent
    /// directory. The list clears in both cases, so the pane moves and the
    /// search closes. An empty list answers `None` (design section 22).
    pub fn enter(&mut self) -> Option<Location> {
        let target = {
            let row = self.rows.get(self.cursor)?;
            if row.is_dir {
                row.at.clone()
            } else {
                row.at.parent().unwrap_or_else(|| row.at.clone())
            }
        };
        self.clear();
        Some(target)
    }

    /// The message for the notification area when the list hit the cap.
    pub fn report(&self) -> Option<String> {
        if self.truncated {
            Some(format!("the list holds the first {MAX_ROWS} rows"))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_shared::Scheme;
    use std::path::PathBuf;

    fn loc(path: &str) -> Location {
        Location::from_parts(Scheme::Local, PathBuf::from(path))
    }

    fn rows(paths: &[(&str, bool)]) -> ResultList {
        let mut list = ResultList::new();
        list.push_batch(paths.iter().map(|(path, is_dir)| (loc(path), *is_dir)));
        list
    }

    #[test]
    fn three_results_make_three_rows_with_the_name_and_the_directory() {
        let list = rows(&[
            ("/work/src/main.rs", false),
            ("/work/docs", true),
            ("/work/notes.txt", false),
        ]);
        assert_eq!(list.rows.len(), 3);
        assert_eq!(list.rows[0].name, "main.rs");
        assert_eq!(list.rows[0].dir, "/work/src");
        assert_eq!(list.rows[1].name, "docs");
        assert_eq!(list.rows[1].dir, "/work");
        assert_eq!(list.rows[2].name, "notes.txt");
        assert_eq!(list.rows[2].dir, "/work");
        assert!(list.rows[1].is_dir);
    }

    #[test]
    fn enter_on_a_directory_row_answers_its_location_and_clears_the_list() {
        let mut list = rows(&[("/work/docs", true), ("/work/notes.txt", false)]);
        list.finish();
        assert_eq!(list.enter(), Some(loc("/work/docs")));
        assert!(list.rows.is_empty());
        assert!(!list.done);
        assert_eq!(list.cursor, 0);
        assert!(list.selected().is_none());
    }

    #[test]
    fn enter_on_a_file_row_answers_the_parent_directory() {
        let mut list = rows(&[("/work/src/main.rs", false)]);
        assert_eq!(list.enter(), Some(loc("/work/src")));
        assert!(list.rows.is_empty());
    }

    #[test]
    fn enter_on_an_empty_list_gives_none() {
        let mut list = ResultList::new();
        assert_eq!(list.enter(), None);
        assert!(list.rows.is_empty());
    }

    #[test]
    fn the_cursor_wraps_at_both_ends() {
        let mut list = rows(&[("/a/one", false), ("/a/two", false), ("/a/three", false)]);
        assert_eq!(list.selected().unwrap().name, "one");
        list.up();
        assert_eq!(list.selected().unwrap().name, "three");
        list.down();
        assert_eq!(list.selected().unwrap().name, "one");
        list.down();
        assert_eq!(list.selected().unwrap().name, "two");
    }

    #[test]
    fn a_full_list_sets_truncated_and_reports_the_cap() {
        let mut list = ResultList::new();
        let batch = (0..=MAX_ROWS).map(|index| (loc(&format!("/a/{index}")), false));
        list.push_batch(batch);
        list.finish();
        assert_eq!(list.rows.len(), MAX_ROWS);
        assert!(list.truncated);
        assert!(list.done);
        assert_eq!(
            list.report(),
            Some("the list holds the first 100000 rows".to_string())
        );
        list.clear();
        assert!(list.rows.is_empty());
        assert!(!list.truncated);
        assert_eq!(list.report(), None);
    }
}
