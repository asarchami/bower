//! The recursive result list (design section 22).
//!
//! The list holds plain data and pure functions. It runs no file system call
//! and it starts no thread. The caller sends rows as the engine streams them.
//! `pane:enter` on a row clears the list, so the search closes.

use std::path::Path;

use bower_fs::find::ContentMatch;
use bower_shared::Location;

/// The row cap of the list (design section 22).
pub const MAX_ROWS: usize = 100_000;

/// The number of rows that the recursive modal draws at one time
/// (design section 11).
pub const RECURSIVE_WINDOW: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
/// The line facts of one content-search row (`find:content`, R-10, A-6).
pub struct ContentLine {
    /// The one-based line number of the match.
    pub line: u32,
    /// The one-based column number of the match.
    pub column: u32,
    /// The matched line text.
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq)]
/// One drawn row of the result list.
///
/// The row carries the full location, the name, and the parent directory as
/// text. `is_dir` comes from the caller, because a path alone tells no kind.
/// A content-search row also carries its line facts.
pub struct ResultRow {
    /// The full location of the entry.
    pub at: Location,
    /// The name text of the entry.
    pub name: String,
    /// The parent directory text of the entry.
    pub dir: String,
    /// True when the entry is a directory.
    pub is_dir: bool,
    /// The matched line facts for a content-search row (R-10, A-6).
    pub content: Option<ContentLine>,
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
        content: None,
    }
}

/// Build one content-search row from one match below `root` (R-10, A-6).
///
/// The row name is the path relative to the search root, so the modal draws
/// `<relative_path>:<line>  <snippet>`.
pub fn content_row_of(root: &Path, found: &ContentMatch) -> ResultRow {
    let relative = found.path.strip_prefix(root).unwrap_or(&found.path);
    let name = relative.to_string_lossy().into_owned();
    let at = Location::new_local(&found.path);
    let dir = found
        .path
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_default();
    ResultRow {
        at,
        name,
        dir,
        is_dir: false,
        content: Some(ContentLine {
            line: found.line,
            column: found.column,
            snippet: found.snippet.clone(),
        }),
    }
}

impl ResultRow {
    /// The display text of one content-search row (R-10, A-6).
    pub fn content_text(&self) -> Option<String> {
        let content = self.content.as_ref()?;
        Some(format!(
            "{}:{}  {}",
            self.name, content.line, content.snippet
        ))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
/// The state of one recursive result list.
pub struct ResultList {
    /// The rows of the result list, in arrival order.
    pub rows: Vec<ResultRow>,
    /// The row under the cursor.
    pub cursor: usize,
    /// The index of the top row of the visible window.
    pub first: usize,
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

    /// Add one batch of content-search rows below `root` (R-10, A-6).
    pub fn push_content_batch(
        &mut self,
        matches: impl IntoIterator<Item = ContentMatch>,
        root: &Path,
    ) {
        for found in matches {
            if self.rows.len() >= MAX_ROWS {
                self.truncated = true;
                return;
            }
            self.rows.push(content_row_of(root, &found));
        }
    }

    /// Replace the rows with one content-search batch (R-10, A-6).
    pub fn replace_content(
        &mut self,
        matches: impl IntoIterator<Item = ContentMatch>,
        root: &Path,
    ) {
        self.rows.clear();
        self.cursor = 0;
        self.first = 0;
        self.truncated = false;
        self.push_content_batch(matches, root);
    }

    /// Mark the stream as complete.
    pub fn finish(&mut self) {
        self.done = true;
    }

    /// Replace the rows and select the first row (R-211, D-203).
    ///
    /// The call resets the cursor and the visible window. The call keeps the
    /// `done` flag because a finished scan stays finished across a new query.
    /// The new rows set `truncated` when they reach the cap.
    pub fn replace(&mut self, rows: impl IntoIterator<Item = (Location, bool)>) {
        self.rows.clear();
        self.cursor = 0;
        self.first = 0;
        self.truncated = false;
        self.push_batch(rows);
    }

    /// The rows of the visible window, with at most `window` rows.
    ///
    /// The slice starts at `first`. A `first` past the rows gives an empty
    /// slice.
    pub fn visible(&self, window: usize) -> &[ResultRow] {
        let start = self.first.min(self.rows.len());
        let end = start.saturating_add(window).min(self.rows.len());
        &self.rows[start..end]
    }

    /// Move the visible window by `delta` rows and keep the cursor (D-207).
    ///
    /// A positive delta moves the window down, so later rows show. The window
    /// stays full when the rows can fill it. The selection stays unchanged.
    pub fn scroll(&mut self, delta: i32, window: usize) {
        let max_first = self.rows.len().saturating_sub(window);
        let next = if delta >= 0 {
            self.first.saturating_add(delta as usize)
        } else {
            self.first.saturating_sub(delta.unsigned_abs() as usize)
        };
        self.first = next.min(max_first);
    }

    /// Move the visible window so that the cursor stays inside it (D-207).
    ///
    /// The call clamps the cursor to the last row when the rows shrink. The
    /// call keeps the window full when the rows can fill it.
    pub fn follow_cursor(&mut self, window: usize) {
        if self.rows.is_empty() {
            self.cursor = 0;
            self.first = 0;
            return;
        }
        if self.cursor >= self.rows.len() {
            self.cursor = self.rows.len() - 1;
        }
        if window == 0 {
            self.first = self.cursor;
            return;
        }
        if self.cursor < self.first {
            self.first = self.cursor;
        } else if self.cursor >= self.first.saturating_add(window) {
            self.first = self.cursor + 1 - window;
        }
        let max_first = self.rows.len().saturating_sub(window);
        self.first = self.first.min(max_first);
    }

    /// Drop the rows and reset the flags and the cursor.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.cursor = 0;
        self.first = 0;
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
    fn replace_resets_the_rows_cursor_and_window_and_keeps_done() {
        let mut list = rows(&[("/a/one", false), ("/a/two", false)]);
        list.finish();
        list.cursor = 1;
        list.first = 1;
        list.replace([(loc("/b/three"), false), (loc("/b/four"), false)]);
        assert_eq!(list.rows.len(), 2);
        assert_eq!(list.rows[0].name, "three");
        assert_eq!(list.cursor, 0);
        assert_eq!(list.first, 0);
        assert!(list.done);
        assert!(!list.truncated);
    }

    #[test]
    fn replace_sets_truncated_at_the_cap() {
        let mut list = rows(&[("/a/one", false)]);
        let full = (0..=MAX_ROWS).map(|index| (loc(&format!("/b/{index}")), false));
        list.replace(full);
        assert_eq!(list.rows.len(), MAX_ROWS);
        assert!(list.truncated);
    }

    #[test]
    fn visible_returns_the_window_slice_and_clamps_at_the_end() {
        let mut list = rows(&[
            ("/a/0", false),
            ("/a/1", false),
            ("/a/2", false),
            ("/a/3", false),
        ]);
        assert_eq!(list.visible(2).len(), 2);
        assert_eq!(list.visible(2)[0].name, "0");
        list.first = 2;
        let window = list.visible(2);
        assert_eq!(window.len(), 2);
        assert_eq!(window[0].name, "2");
        assert_eq!(window[1].name, "3");
        list.first = 3;
        assert_eq!(list.visible(12).len(), 1);
        list.first = 10;
        assert!(list.visible(12).is_empty());
    }

    #[test]
    fn scroll_moves_the_window_without_moving_the_cursor() {
        let mut list = ResultList::new();
        let rows: Vec<(Location, bool)> = (0..20)
            .map(|index| (loc(&format!("/a/{index}")), false))
            .collect();
        list.replace(rows);
        list.cursor = 3;
        list.scroll(4, 12);
        assert_eq!(list.first, 4);
        assert_eq!(list.cursor, 3, "the wheel keeps the selection");
        list.scroll(100, 12);
        assert_eq!(list.first, 8, "the window stays full when rows fill it");
        list.scroll(-3, 12);
        assert_eq!(list.first, 5);
        list.scroll(-100, 12);
        assert_eq!(list.first, 0);
        assert_eq!(list.cursor, 3);
    }

    #[test]
    fn scroll_keeps_the_window_at_zero_when_rows_fit() {
        let mut list = rows(&[("/a/0", false), ("/a/1", false)]);
        list.scroll(5, 12);
        assert_eq!(list.first, 0);
        assert_eq!(list.visible(12).len(), 2);
    }

    #[test]
    fn follow_cursor_keeps_the_cursor_inside_the_window() {
        let mut list = ResultList::new();
        let rows: Vec<(Location, bool)> = (0..20)
            .map(|index| (loc(&format!("/a/{index}")), false))
            .collect();
        list.replace(rows);
        list.cursor = 13;
        list.follow_cursor(12);
        assert_eq!(list.first, 2);
        assert!(list.visible(12).iter().any(|row| row.name == "13"));
        list.cursor = 1;
        list.follow_cursor(12);
        assert_eq!(list.first, 1);
        list.cursor = 19;
        list.follow_cursor(12);
        assert_eq!(list.first, 8);
    }

    #[test]
    fn push_batch_keeps_the_cursor_and_window() {
        let mut list = rows(&[("/a/0", false), ("/a/1", false)]);
        list.cursor = 1;
        list.first = 0;
        list.push_batch([(loc("/a/2"), false)]);
        assert_eq!(list.cursor, 1);
        assert_eq!(list.first, 0);
        assert_eq!(list.rows.len(), 3);
    }

    #[test]
    fn content_rows_show_the_relative_path_line_and_snippet() {
        let root = std::path::Path::new("/work");
        let found = ContentMatch {
            path: PathBuf::from("/work/src/main.rs"),
            line: 3,
            column: 5,
            snippet: "let x = 1;".to_string(),
        };
        let mut list = ResultList::new();
        list.replace_content([found], root);
        assert_eq!(list.rows.len(), 1);
        let row = &list.rows[0];
        assert_eq!(row.at, loc("/work/src/main.rs"));
        assert_eq!(row.name, "src/main.rs");
        assert_eq!(
            row.content_text().as_deref(),
            Some("src/main.rs:3  let x = 1;")
        );
        assert_eq!(row.content.as_ref().map(|line| line.column), Some(5));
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
