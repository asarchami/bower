//! The local search over the loaded listing (R-73, R-74, R-75, design
//! section 22).
//!
//! The module holds plain data and pure functions. It runs no file system call
//! and it starts no thread. The io pool calls `search_entries` in W9, and the
//! generation key drops a stale result (DR-11).

use bower_fs::Glob;
use bower_shared::Entry;

/// The score of a match at the start of the name.
const START_POINTS: u32 = 100;

/// The score of a substring match inside the name.
const INSIDE_POINTS: u32 = 50;

/// The score of one character of a fuzzy match.
const FUZZY_POINTS: u32 = 10;

/// The extra score of one adjacent pair of a fuzzy match.
const ADJACENT_POINTS: u32 = 1;

/// The score of one query against one name, or `None` for no match.
///
/// The comparison ignores the case. A match at the start of the name gives
/// 100. A substring match inside the name gives 50. A plain match therefore
/// wins over a fuzzy match (R-74). A fuzzy subsequence gives 10 plus one point
/// for each adjacent pair. A query character that the name lacks gives `None`.
/// An empty query matches every name with the score 0.
pub fn score(query: &str, name: &str) -> Option<u32> {
    let query = query.to_lowercase();
    if query.is_empty() {
        return Some(0);
    }
    let name = name.to_lowercase();
    if name.starts_with(&query) {
        return Some(START_POINTS);
    }
    if name.contains(&query) {
        return Some(INSIDE_POINTS);
    }
    fuzzy_score(&query, &name)
}

/// The score of a fuzzy subsequence, or `None` when the name lacks one
/// character of the query.
///
/// The scan takes the leftmost match of each character, so the score is not
/// always the highest possible one.
fn fuzzy_score(query: &str, name: &str) -> Option<u32> {
    let mut wanted = query.chars();
    let mut target = wanted.next()?;
    let mut total = FUZZY_POINTS;
    let mut last: Option<usize> = None;
    for (index, character) in name.chars().enumerate() {
        if character != target {
            continue;
        }
        if last.is_some_and(|last| last + 1 == index) {
            total += ADJACENT_POINTS;
        }
        last = Some(index);
        match wanted.next() {
            Some(next) => target = next,
            None => return Some(total),
        }
    }
    None
}

/// The row indexes that match the query, best score first.
///
/// Two rows with the same score stay in listing order, so a typed prefix keeps
/// the order (R-74). A name with no match gives no row (R-73, R-75).
pub fn search_entries(entries: &[Entry], query: &str) -> Vec<usize> {
    let mut ranked: Vec<(u32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let score = score(query, entry.name_lossy().as_ref())?;
            Some((score, index))
        })
        .collect();
    ranked.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    ranked.into_iter().map(|(_, index)| index).collect()
}

/// Keep the rows that the glob accepts.
///
/// The search reads the filtered list (design section 22). A `None` glob keeps
/// every row. A row index that the list does not hold drops.
pub fn filter_rows(rows: &[usize], glob: Option<&Glob>, entries: &[Entry]) -> Vec<usize> {
    rows.iter()
        .copied()
        .filter(|index| match entries.get(*index) {
            Some(entry) => glob.is_none_or(|glob| glob.matches(entry)),
            None => false,
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The state of one local search.
pub struct SearchState {
    pub query: String,
    pub generation: u64,
    pub rows: Vec<usize>,
}

impl SearchState {
    /// Store the query and bump the generation.
    ///
    /// The answer is the new generation. The io pool sends it back with the
    /// rows (DR-11).
    pub fn set_query(&mut self, query: &str) -> u64 {
        self.query.clear();
        self.query.push_str(query);
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    /// Replace the rows when the generation is the current one.
    ///
    /// An older generation gives false and keeps the last good rows (DR-11).
    pub fn accept(&mut self, generation: u64, rows: Vec<usize>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.rows = rows;
        true
    }

    /// The row indexes of the last accepted result.
    pub fn current(&self) -> &[usize] {
        &self.rows
    }

    /// True when the last accepted result holds no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Clear the query and the rows.
    ///
    /// The generation moves too, so a result that returns later drops (DR-11).
    pub fn close(&mut self) {
        self.query.clear();
        self.rows.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(items: &[&str]) -> Vec<Entry> {
        items.iter().map(|name| Entry::file(*name)).collect()
    }

    #[test]
    fn a_typed_prefix_keeps_the_order_of_the_matches() {
        let entries = names(&["notes.txt", "src", "snap.txt"]);
        assert_eq!(search_entries(&entries, "no"), vec![0]);
        assert_eq!(search_entries(&entries, "n"), vec![0, 2]);
        assert_eq!(search_entries(&entries, ""), vec![0, 1, 2]);
    }

    #[test]
    fn a_plain_match_ranks_above_a_fuzzy_match() {
        assert_eq!(score("s", "src"), Some(100));
        assert_eq!(score("s", "notes.txt"), Some(50));
        // The fuzzy score of `stx` in `notes.txt` is 10 plus one adjacent pair.
        assert_eq!(score("stx", "notes.txt"), Some(11));
        assert_eq!(score("stx", "src"), None);
        let entries = names(&["notes.txt", "src", "snap.txt"]);
        assert_eq!(search_entries(&entries, "s"), vec![1, 2, 0]);
    }

    #[test]
    fn a_stale_generation_keeps_the_last_rows() {
        let mut state = SearchState::default();
        let first = state.set_query("no");
        assert_eq!(first, 1);
        assert!(state.accept(first, vec![0]));
        let second = state.set_query("n");
        assert_eq!(second, 2);
        assert!(!state.accept(first, vec![2]));
        assert_eq!(state.current(), &[0]);
        assert!(state.accept(second, vec![0, 2]));
        assert_eq!(state.current(), &[0, 2]);
        assert!(!state.is_empty());
        state.close();
        assert!(state.query.is_empty());
        assert!(state.is_empty());
    }

    #[test]
    fn a_glob_filter_drops_the_rows_that_do_not_match() {
        let entries = names(&["notes.txt", "src", "snap.txt"]);
        let rows = vec![0, 1, 2];
        let glob = Glob::parse("*.txt").expect("the pattern is valid");
        assert_eq!(filter_rows(&rows, Some(&glob), &entries), vec![0, 2]);
        assert_eq!(filter_rows(&rows, None, &entries), vec![0, 1, 2]);
    }
}
