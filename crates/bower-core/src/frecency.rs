//! The pure frecency store of visited directories (R-2, A-2, C-2).
//!
//! The store holds no file system call. The caller loads and saves the rows
//! through the persistence seam.

use std::path::{Path, PathBuf};

/// The largest count of rows that the store keeps (A-2).
pub const MAX_ENTRIES: usize = 200;

/// The half-life of one score in seconds: 30 days (A-2).
pub const HALF_LIFE_SECONDS: u64 = 30 * 24 * 60 * 60;

/// The largest count of rows that the store keeps (A-2).
pub const MAX_ROWS: usize = MAX_ENTRIES;

#[derive(Clone, Debug, PartialEq)]
/// One directory row of the frecency index (A-2).
pub struct FrecencyRow {
    /// The visited directory path.
    pub path: PathBuf,
    /// The visit score at the time of `last_visit`.
    pub score: f64,
    /// The last visit time in seconds from the Unix epoch.
    pub last_visit: u64,
}

impl FrecencyRow {
    /// The score decayed from `last_visit` to `now` (A-2).
    pub fn decayed_score(&self, now: u64) -> f64 {
        let elapsed = now.saturating_sub(self.last_visit);
        self.score * decay_factor(elapsed)
    }
}

/// The decay factor of `elapsed` seconds with the 30-day half-life.
fn decay_factor(elapsed: u64) -> f64 {
    if elapsed == 0 {
        return 1.0;
    }
    let half_lives = elapsed as f64 / HALF_LIFE_SECONDS as f64;
    0.5_f64.powf(half_lives)
}

#[derive(Clone, Debug, Default, PartialEq)]
/// The pure frecency store of visited local directories (R-2, A-2).
pub struct FrecencyStore {
    rows: Vec<FrecencyRow>,
}

impl FrecencyStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store with the given rows, capped at the entry limit.
    pub fn from_rows(rows: impl IntoIterator<Item = FrecencyRow>) -> Self {
        let mut store = Self {
            rows: rows.into_iter().collect(),
        };
        let now = store
            .rows
            .iter()
            .map(|row| row.last_visit)
            .max()
            .unwrap_or(0);
        store.truncate(now);
        store
    }

    /// The stored rows.
    pub fn rows(&self) -> &[FrecencyRow] {
        &self.rows
    }

    /// Take the stored rows out of the store.
    pub fn into_rows(self) -> Vec<FrecencyRow> {
        self.rows
    }

    /// The number of stored rows.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// True when the store holds no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Record one visit at `now` in seconds from the Unix epoch (A-2).
    ///
    /// The score of a known path decays from its last visit and gains one.
    /// A new path starts at one. The call drops the least frecent rows above
    /// the 200-entry cap.
    pub fn record_visit(&mut self, path: impl AsRef<Path>, now: u64) {
        let path = path.as_ref();
        if let Some(row) = self.rows.iter_mut().find(|row| row.path == path) {
            row.score = row.decayed_score(now) + 1.0;
            row.last_visit = now;
        } else {
            self.rows.push(FrecencyRow {
                path: path.to_path_buf(),
                score: 1.0,
                last_visit: now,
            });
        }
        self.truncate(now);
    }

    /// Rank the rows at `now`, filtered by `query` (R-2, A-2).
    ///
    /// An empty query keeps every row. Any other query matches a path that
    /// contains its text without case. The call answers the rows with their
    /// score decayed to `now`, most frecent first.
    pub fn ranked(&self, now: u64, query: impl AsRef<str>) -> Vec<FrecencyRow> {
        let query = query.as_ref();
        let mut rows: Vec<FrecencyRow> = self
            .rows
            .iter()
            .filter_map(|row| {
                if !query.is_empty() {
                    let path = row.path.to_string_lossy();
                    if !path.to_lowercase().contains(&query.to_lowercase()) {
                        return None;
                    }
                }
                Some(FrecencyRow {
                    path: row.path.clone(),
                    score: row.decayed_score(now),
                    last_visit: row.last_visit,
                })
            })
            .collect();
        rows.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| right.last_visit.cmp(&left.last_visit))
                .then_with(|| left.path.cmp(&right.path))
        });
        rows
    }

    /// Drop rows above the cap, lowest decayed score first.
    fn truncate(&mut self, now: u64) {
        while self.rows.len() > MAX_ENTRIES {
            let Some(index) = self
                .rows
                .iter()
                .enumerate()
                .min_by(|(_, left), (_, right)| {
                    left.decayed_score(now)
                        .total_cmp(&right.decayed_score(now))
                        .then_with(|| left.last_visit.cmp(&right.last_visit))
                        .then_with(|| left.path.cmp(&right.path))
                })
                .map(|(index, _)| index)
            else {
                break;
            };
            self.rows.remove(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(left: f64, right: f64) -> bool {
        (left - right).abs() < 1e-9
    }

    #[test]
    fn a_visit_starts_at_one_and_repeated_visits_add_one() {
        let mut store = FrecencyStore::new();
        store.record_visit("/tmp/a", 100);
        store.record_visit("/tmp/a", 100);
        assert_eq!(store.len(), 1);
        let ranked = store.ranked(100, "");
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].path, Path::new("/tmp/a"));
        assert!(close(ranked[0].score, 2.0));
        assert_eq!(ranked[0].last_visit, 100);
    }

    #[test]
    fn the_score_halves_after_thirty_days() {
        let mut store = FrecencyStore::new();
        store.record_visit("/tmp/a", 0);
        let ranked = store.ranked(HALF_LIFE_SECONDS, "");
        assert!(close(ranked[0].score, 0.5), "got {}", ranked[0].score);
    }

    #[test]
    fn a_visit_decays_the_old_score_before_it_adds_one() {
        let mut store = FrecencyStore::new();
        store.record_visit("/tmp/a", 0);
        store.record_visit("/tmp/a", HALF_LIFE_SECONDS);
        let row = &store.rows()[0];
        assert!(close(row.score, 1.5), "got {}", row.score);
        assert_eq!(row.last_visit, HALF_LIFE_SECONDS);
    }

    #[test]
    fn ranked_puts_the_higher_score_first_and_filters_by_query() {
        let mut store = FrecencyStore::new();
        store.record_visit("/home/ada/projects", 100);
        store.record_visit("/home/ada/projects", 100);
        store.record_visit("/var/log", 100);
        store.record_visit("/home/ada/downloads", 100);
        let ranked = store.ranked(100, "ADA");
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].path, Path::new("/home/ada/projects"));
        assert_eq!(ranked[1].path, Path::new("/home/ada/downloads"));
        assert_eq!(store.ranked(100, "log").len(), 1);
        assert_eq!(store.ranked(100, "missing").len(), 0);
    }

    #[test]
    fn the_store_keeps_at_most_two_hundred_rows() {
        let mut store = FrecencyStore::new();
        for index in 0..205 {
            store.record_visit(format!("/tmp/{index:03}"), 100);
        }
        assert_eq!(store.len(), MAX_ENTRIES);
        assert_eq!(store.ranked(100, "").len(), MAX_ENTRIES);
    }

    #[test]
    fn the_store_keeps_the_more_frecent_rows_at_the_cap() {
        let mut store = FrecencyStore::new();
        for _ in 0..5 {
            store.record_visit("/tmp/keep", 100);
        }
        for index in 0..200 {
            store.record_visit(format!("/tmp/{index:03}"), 100);
        }
        assert_eq!(store.len(), MAX_ENTRIES);
        let ranked = store.ranked(100, "");
        assert_eq!(ranked[0].path, Path::new("/tmp/keep"));
    }
}
