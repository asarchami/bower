//! The full favorite-file list overlay (R-164, R-165).
//!
//! The panel shows each file favorite name and parent path. The list uses a
//! ten-row window, so a long list keeps the cursor in view.
//!
//! The panel reads `bower_core::SidebarState` only. It calls no file system.

use bower_core::{Place, SidebarState};

/// The count of rows that the panel shows at once.
pub const FAVORITE_FILE_ROWS: usize = 10;

/// The text of the one row of an empty list (R-165).
pub const EMPTY_ROW: &str = "no favorite files";

#[derive(Clone, Debug, PartialEq, Eq)]
/// One drawn row of the favorite-file overlay (R-165).
pub struct FavoriteFileLine {
    /// The display name of the favorite file.
    pub name: String,
    /// The parent path of the favorite file.
    pub parent: String,
}

impl FavoriteFileLine {
    /// Build one row from a favorite file place (R-165).
    pub fn new(place: &Place) -> Self {
        let parent = place
            .at
            .parent()
            .map(|parent| parent.to_string())
            .unwrap_or_default();
        Self {
            name: place.name.clone(),
            parent,
        }
    }

    /// The one text line of the row.
    pub fn line(&self) -> String {
        format!("{}  {}", self.name, self.parent)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The full favorite-file panel (R-165).
pub struct FavoriteFilesPanel {
    /// The rows in list order.
    pub rows: Vec<FavoriteFileLine>,
    /// The row under the cursor.
    pub cursor: usize,
    /// The index of the top row of the window.
    pub first: usize,
}

impl FavoriteFilesPanel {
    /// Build the panel from the sidebar file favorites and one cursor row.
    pub fn new(state: &SidebarState, cursor: usize) -> Self {
        let rows: Vec<FavoriteFileLine> = state
            .favorite_files
            .iter()
            .map(FavoriteFileLine::new)
            .collect();
        let cursor = cursor.min(rows.len().saturating_sub(1));
        let mut panel = Self {
            rows,
            cursor,
            first: 0,
        };
        panel.follow();
        panel
    }

    /// Move the window so the cursor stays inside it.
    pub fn follow(&mut self) {
        if self.cursor < self.first {
            self.first = self.cursor;
        } else if self.cursor >= self.first.saturating_add(FAVORITE_FILE_ROWS) {
            self.first = (self.cursor + 1).saturating_sub(FAVORITE_FILE_ROWS);
        }
        let last_first = self.rows.len().saturating_sub(FAVORITE_FILE_ROWS);
        self.first = self.first.min(last_first);
    }

    /// The rows the panel shows at once, from `first`.
    pub fn window(&self) -> &[FavoriteFileLine] {
        let start = self.first.min(self.rows.len());
        let end = start
            .saturating_add(FAVORITE_FILE_ROWS)
            .min(self.rows.len());
        &self.rows[start..end]
    }

    /// The row under the cursor.
    pub fn selected(&self) -> Option<&FavoriteFileLine> {
        self.rows.get(self.cursor)
    }

    /// Move the cursor one row down, and stop at the last row.
    pub fn down(&mut self) {
        self.cursor = (self.cursor + 1).min(self.rows.len().saturating_sub(1));
        self.follow();
    }

    /// Move the cursor one row up, and stop at the first row.
    pub fn up(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
        self.follow();
    }

    /// The text of every row, or one empty row when the list is empty.
    pub fn lines(&self) -> Vec<String> {
        if self.rows.is_empty() {
            return vec![EMPTY_ROW.to_string()];
        }
        self.rows.iter().map(FavoriteFileLine::line).collect()
    }

    /// The count line of the panel header.
    pub fn count_line(&self) -> String {
        match self.rows.len() {
            1 => "1 favorite file".to_string(),
            count => format!("{count} favorite files"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_core::PlaceKind;
    use bower_shared::{IconId, Location};

    /// One file favorite place with a local path.
    fn place(name: &str, path: &str) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new("file"),
            at: Location::new_local(path),
            kind: PlaceKind::FavoriteFile,
        }
    }

    /// One sidebar state with the given file favorite places.
    fn state_of(places: Vec<Place>) -> SidebarState {
        SidebarState {
            favorite_files: places,
            ..SidebarState::default()
        }
    }

    #[test]
    fn an_empty_list_draws_one_empty_row_and_keeps_the_cursor() {
        let state = SidebarState::default();
        let mut panel = FavoriteFilesPanel::new(&state, 5);
        assert!(panel.rows.is_empty());
        assert_eq!(panel.cursor, 0);
        assert_eq!(panel.first, 0);
        assert!(panel.window().is_empty());
        assert!(panel.selected().is_none());
        assert_eq!(panel.lines(), vec![EMPTY_ROW.to_string()]);
        panel.down();
        panel.up();
        assert_eq!(panel.cursor, 0);
        assert_eq!(panel.count_line(), "0 favorite files");
    }

    #[test]
    fn a_row_holds_the_name_and_the_parent_path() {
        let state = state_of(vec![place("Notes", "/tmp/one/notes.txt")]);
        let panel = FavoriteFilesPanel::new(&state, 0);
        assert_eq!(panel.rows.len(), 1);
        assert_eq!(panel.rows[0].name, "Notes");
        assert_eq!(panel.rows[0].parent, "/tmp/one");
        assert_eq!(panel.lines(), vec!["Notes  /tmp/one".to_string()]);
        assert_eq!(panel.count_line(), "1 favorite file");
        let no_parent = FavoriteFileLine::new(&place("Root", "/"));
        assert_eq!(no_parent.parent, "");
    }

    #[test]
    fn the_window_follows_the_cursor_and_stops_at_the_bounds() {
        let places: Vec<Place> = (0..25)
            .map(|index| {
                let name = format!("file{index:02}.txt");
                let path = format!("/tmp/one/{name}");
                place(&name, &path)
            })
            .collect();
        let state = state_of(places);
        let mut panel = FavoriteFilesPanel::new(&state, 0);
        assert_eq!(panel.window().len(), FAVORITE_FILE_ROWS);
        assert_eq!(panel.window()[0].name, "file00.txt");
        for _ in 0..10 {
            panel.down();
        }
        assert_eq!(panel.cursor, 10);
        assert_eq!(panel.first, 1);
        assert_eq!(panel.window()[0].name, "file01.txt");
        assert_eq!(
            panel.window().last().map(|row| row.name.as_str()),
            Some("file10.txt")
        );
        for _ in 0..20 {
            panel.down();
        }
        assert_eq!(panel.cursor, 24, "the cursor stops at the last row");
        assert_eq!(panel.first, 15);
        assert_eq!(panel.window().len(), FAVORITE_FILE_ROWS);
        assert_eq!(
            panel.window().last().map(|row| row.name.as_str()),
            Some("file24.txt")
        );
        for _ in 0..24 {
            panel.up();
        }
        assert_eq!(panel.cursor, 0);
        assert_eq!(panel.first, 0);
        panel.up();
        assert_eq!(panel.cursor, 0, "the cursor stops at the first row");
        assert_eq!(
            panel.selected().map(|row| row.name.as_str()),
            Some("file00.txt")
        );
    }

    #[test]
    fn a_cursor_past_the_rows_clamps_to_the_last_row() {
        let places: Vec<Place> = (0..25)
            .map(|index| {
                let name = format!("file{index:02}.txt");
                let path = format!("/tmp/one/{name}");
                place(&name, &path)
            })
            .collect();
        let state = state_of(places);
        let panel = FavoriteFilesPanel::new(&state, 99);
        assert_eq!(panel.cursor, 24);
        assert_eq!(panel.first, 15);
        assert_eq!(
            panel.selected().map(|row| row.name.as_str()),
            Some("file24.txt")
        );
    }
}
