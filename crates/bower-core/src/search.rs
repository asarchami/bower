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

/// The score of a whole-name wildcard match (D-195).
pub const WILDCARD_POINTS: u32 = 100;

/// One part of a compiled wildcard query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WildcardToken {
    /// `*` matches zero or more characters.
    Star,
    /// `%` matches exactly one character.
    Percent,
    /// A lower-case literal character.
    Literal(char),
}

/// A query that `compile_query` prepares for many names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameQuery {
    /// A plain query with an empty or fuzzy name match.
    Fuzzy(String),
    /// A whole-name query with `*` or `%` wildcards.
    Wildcard(Vec<WildcardToken>),
}

/// Compile a query once before the caller matches many names.
///
/// A query without `*` or `%` becomes `NameQuery::Fuzzy` and holds the
/// lower-case query. A query with a wildcard becomes a token list (R-204).
pub fn compile_query(query: &str) -> NameQuery {
    let query = query.to_lowercase();
    if !query.contains('*') && !query.contains('%') {
        return NameQuery::Fuzzy(query);
    }
    let tokens = query
        .chars()
        .map(|character| match character {
            '*' => WildcardToken::Star,
            '%' => WildcardToken::Percent,
            other => WildcardToken::Literal(other),
        })
        .collect();
    NameQuery::Wildcard(tokens)
}

/// The score of one compiled query against one name, or `None` for no match.
///
/// Plain queries use fuzzy scoring. A query with a wildcard matches the whole
/// name and gives `WILDCARD_POINTS` (D-195). The comparison ignores the case
/// on both sides (R-203, R-204).
pub fn match_name(query: &NameQuery, name: &str) -> Option<u32> {
    match query {
        NameQuery::Fuzzy(query) => {
            if query.is_ascii() && name.is_ascii() {
                score_ascii(query, name)
            } else {
                score_lower(query, name)
            }
        }
        NameQuery::Wildcard(tokens) => wildcard_matches(tokens, name).then_some(WILDCARD_POINTS),
    }
}

/// The match indexes of one compiled query in one name, or `None` for no
/// match.
///
/// The call returns the char indexes of the original name that the matcher
/// accepts (D-213). A plain query uses the order of `score`: start,
/// substring, then the leftmost fuzzy subsequence. A wildcard query matches
/// the whole name. A `*` token consumes no index. An empty query returns an
/// empty list.
pub fn match_indices(query: &NameQuery, name: &str) -> Option<Vec<usize>> {
    match query {
        NameQuery::Fuzzy(query) => fuzzy_indices(query, name),
        NameQuery::Wildcard(tokens) => wildcard_indices(tokens, name),
    }
}

/// The lower-case characters of one name and their original char index.
fn folded_chars(name: &str) -> Vec<(char, usize)> {
    name.chars()
        .enumerate()
        .flat_map(|(index, character)| character.to_lowercase().map(move |lower| (lower, index)))
        .collect()
}

/// Add one original char index when it differs from the last one.
fn push_index(indexes: &mut Vec<usize>, index: usize) {
    if indexes.last() != Some(&index) {
        indexes.push(index);
    }
}

/// The match indexes of one lower-case plain query.
fn fuzzy_indices(query: &str, name: &str) -> Option<Vec<usize>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    let name = folded_chars(name);
    let query: Vec<char> = query.chars().collect();
    let mut indexes = Vec::new();
    if let Some(prefix) = name.get(..query.len())
        && prefix
            .iter()
            .zip(&query)
            .all(|((character, _), wanted)| character == wanted)
    {
        for &(_, index) in prefix {
            push_index(&mut indexes, index);
        }
        return Some(indexes);
    }
    if let Some(start) = name.windows(query.len()).position(|window| {
        window
            .iter()
            .zip(&query)
            .all(|((character, _), wanted)| character == wanted)
    }) {
        for &(_, index) in &name[start..start + query.len()] {
            push_index(&mut indexes, index);
        }
        return Some(indexes);
    }
    let mut wanted = query.iter();
    let mut target = wanted.next()?;
    for (character, index) in name {
        if character != *target {
            continue;
        }
        push_index(&mut indexes, index);
        match wanted.next() {
            Some(next) => target = next,
            None => return Some(indexes),
        }
    }
    None
}

/// The lower-case name characters with their original char index.
type FoldedPeek = std::iter::Peekable<std::vec::IntoIter<(char, usize)>>;

/// The match indexes of one wildcard query.
///
/// A `Literal` or `Percent` token records the char indexes that it consumes.
/// A `Star` token consumes characters with no index.
fn wildcard_indices(tokens: &[WildcardToken], name: &str) -> Option<Vec<usize>> {
    let mut chars: FoldedPeek = folded_chars(name).into_iter().peekable();
    let mut index = 0;
    let mut star: Option<(usize, FoldedPeek, usize)> = None;
    let mut indexes = Vec::new();
    loop {
        if index == tokens.len() {
            if chars.peek().is_none() {
                return Some(indexes);
            }
        } else {
            match &tokens[index] {
                WildcardToken::Star => {
                    index += 1;
                    star = Some((index, chars.clone(), indexes.len()));
                    continue;
                }
                WildcardToken::Percent => {
                    if let Some((_, original)) = chars.next() {
                        push_index(&mut indexes, original);
                        index += 1;
                        continue;
                    }
                }
                WildcardToken::Literal(character) => {
                    if let Some((next, original)) = chars.peek().copied()
                        && next == *character
                    {
                        chars.next();
                        push_index(&mut indexes, original);
                        index += 1;
                        continue;
                    }
                }
            }
        }
        let Some((star_index, star_chars, star_len)) = star.as_mut() else {
            return None;
        };
        if star_chars.next().is_none() {
            return None;
        }
        index = *star_index;
        indexes.truncate(*star_len);
        chars = star_chars.clone();
    }
}

/// The score of one query against one name, or `None` for no match.
///
/// The comparison ignores the case. A match at the start of the name gives
/// 100. A substring match inside the name gives 50. A plain match therefore
/// wins over a fuzzy match (R-74). A fuzzy subsequence gives 10 plus one point
/// for each adjacent pair. A query character that the name lacks gives `None`.
/// An empty query matches every name with the score 0.
pub fn score(query: &str, name: &str) -> Option<u32> {
    score_lower(&query.to_lowercase(), name)
}

/// Fuzzy scoring for a lower-case query and any name.
fn score_lower(query: &str, name: &str) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let name = name.to_lowercase();
    if name.starts_with(query) {
        return Some(START_POINTS);
    }
    if name.contains(query) {
        return Some(INSIDE_POINTS);
    }
    fuzzy_score(query, &name)
}

/// Fuzzy scoring when the lower-case query and the name are ASCII.
fn score_ascii(query: &str, name: &str) -> Option<u32> {
    let query = query.as_bytes();
    let name = name.as_bytes();
    if query.is_empty() {
        return Some(0);
    }
    if name.len() >= query.len()
        && name[..query.len()]
            .iter()
            .zip(query)
            .all(|(left, right)| left.to_ascii_lowercase() == *right)
    {
        return Some(START_POINTS);
    }
    if name.windows(query.len()).any(|window| {
        window
            .iter()
            .zip(query)
            .all(|(left, right)| left.to_ascii_lowercase() == *right)
    }) {
        return Some(INSIDE_POINTS);
    }
    fuzzy_score_ascii(query, name)
}

/// The ASCII form of `fuzzy_score`.
fn fuzzy_score_ascii(query: &[u8], name: &[u8]) -> Option<u32> {
    let mut wanted = query.iter().copied();
    let mut target = wanted.next()?;
    let mut total = FUZZY_POINTS;
    let mut last: Option<usize> = None;
    for (index, byte) in name.iter().enumerate() {
        if byte.to_ascii_lowercase() != target {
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

/// True when the wildcard tokens accept the whole name.
fn wildcard_matches(tokens: &[WildcardToken], name: &str) -> bool {
    let ascii = name.is_ascii()
        && tokens.iter().all(|token| match token {
            WildcardToken::Literal(character) => character.is_ascii(),
            WildcardToken::Star | WildcardToken::Percent => true,
        });
    if ascii {
        greedy_wildcard(
            tokens,
            name.bytes().map(|byte| byte.to_ascii_lowercase() as char),
        )
    } else {
        greedy_wildcard(tokens, name.to_lowercase().chars())
    }
}

/// Match wildcard tokens against the whole lower-case name in linear time.
///
/// The matcher keeps the last `*` position and extends it on a mismatch. The
/// name iterator never moves back, so the scan stays greedy and linear.
fn greedy_wildcard<I>(tokens: &[WildcardToken], chars: I) -> bool
where
    I: Iterator<Item = char> + Clone,
{
    let mut chars = chars.peekable();
    let mut index = 0;
    let mut star: Option<(usize, std::iter::Peekable<I>)> = None;
    loop {
        if index == tokens.len() {
            if chars.peek().is_none() {
                return true;
            }
        } else {
            match &tokens[index] {
                WildcardToken::Star => {
                    index += 1;
                    star = Some((index, chars.clone()));
                    continue;
                }
                WildcardToken::Percent => {
                    if chars.peek().is_some() {
                        chars.next();
                        index += 1;
                        continue;
                    }
                }
                WildcardToken::Literal(character) => {
                    if chars.peek().copied() == Some(*character) {
                        chars.next();
                        index += 1;
                        continue;
                    }
                }
            }
        }
        let Some((star_index, star_chars)) = star.as_mut() else {
            return false;
        };
        if star_chars.next().is_none() {
            return false;
        }
        index = *star_index;
        chars = star_chars.clone();
    }
}

/// The row indexes that match the query, best score first.
///
/// Two rows with the same score stay in listing order, so a typed prefix keeps
/// the order (R-74). A name with no match gives no row (R-73, R-75).
pub fn search_entries(entries: &[Entry], query: &str) -> Vec<usize> {
    let compiled = compile_query(query);
    let mut ranked: Vec<(u32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let score = match_name(&compiled, entry.name_lossy().as_ref())?;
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
    fn a_plain_query_compiles_to_a_lower_case_fuzzy_query() {
        assert_eq!(compile_query("NoTe"), NameQuery::Fuzzy("note".into()));
        assert_eq!(
            compile_query("*.TXT"),
            NameQuery::Wildcard(vec![
                WildcardToken::Star,
                WildcardToken::Literal('.'),
                WildcardToken::Literal('t'),
                WildcardToken::Literal('x'),
                WildcardToken::Literal('t'),
            ])
        );
        assert_eq!(
            compile_query("a%c"),
            NameQuery::Wildcard(vec![
                WildcardToken::Literal('a'),
                WildcardToken::Percent,
                WildcardToken::Literal('c'),
            ])
        );
    }

    #[test]
    fn a_wildcard_matches_the_whole_name_with_case_folding() {
        let query = compile_query("*.TXT");
        assert_eq!(match_name(&query, "notes.txt"), Some(WILDCARD_POINTS));
        assert_eq!(match_name(&query, "Notes.TxT"), Some(WILDCARD_POINTS));
        assert_eq!(match_name(&query, "a.txt"), Some(WILDCARD_POINTS));
        assert_eq!(match_name(&query, "notes.md"), None);
        assert_eq!(match_name(&compile_query("*tar"), "star"), Some(100));
        assert_eq!(match_name(&compile_query("s*"), "notes"), None);
        assert_eq!(match_name(&compile_query("*"), ""), Some(100));
        assert_eq!(match_name(&compile_query("*"), "anything"), Some(100));
    }

    #[test]
    fn a_percent_wildcard_matches_exactly_one_character() {
        let query = compile_query("%");
        assert_eq!(match_name(&query, "a"), Some(100));
        assert_eq!(match_name(&query, ""), None);
        assert_eq!(match_name(&query, "ab"), None);
        let query = compile_query("%.txt");
        assert_eq!(match_name(&query, "a.txt"), Some(100));
        assert_eq!(match_name(&query, "ab.txt"), None);
        let query = compile_query("a%c");
        assert_eq!(match_name(&query, "abc"), Some(100));
        assert_eq!(match_name(&query, "ac"), None);
    }

    #[test]
    fn a_wildcard_with_many_stars_matches_in_order() {
        let query = compile_query("*a*b*c*");
        assert_eq!(match_name(&query, "xxaxbxcxx"), Some(100));
        assert_eq!(match_name(&query, "xxaxcxbxx"), None);
        assert_eq!(match_name(&query, "abc"), Some(100));
        let query = compile_query("*note%");
        assert_eq!(match_name(&query, "mynotes"), Some(100));
        assert_eq!(match_name(&query, "mynote"), None);
    }

    #[test]
    fn a_wildcard_folds_non_ascii_case_on_both_sides() {
        let query = compile_query("Ä%");
        assert_eq!(match_name(&query, "äp"), Some(100));
        assert_eq!(match_name(&query, "Äp"), Some(100));
        assert_eq!(match_name(&query, "äpfel"), None);
        assert_eq!(match_name(&query, "ap"), None);
    }

    #[test]
    fn wildcard_matches_keep_listing_order() {
        let entries = names(&["snap.txt", "src", "notes.txt", "src.rs"]);
        assert_eq!(search_entries(&entries, "*.txt"), vec![0, 2]);
        assert_eq!(search_entries(&entries, "s*"), vec![0, 1, 3]);
        assert_eq!(search_entries(&entries, "%rc"), vec![1]);
        assert_eq!(
            search_entries(&entries, "*.TXT"),
            vec![0, 2],
            "a wildcard ignores case"
        );
    }

    #[test]
    fn match_indices_finds_plain_start_substring_and_fuzzy_chars() {
        assert_eq!(
            match_indices(&compile_query("Al"), "alpha.txt"),
            Some(vec![0, 1])
        );
        assert_eq!(
            match_indices(&compile_query("ta"), "beta.txt"),
            Some(vec![2, 3])
        );
        assert_eq!(
            match_indices(&compile_query("gm"), "gamma.txt"),
            Some(vec![0, 2])
        );
        assert_eq!(
            match_indices(&compile_query("stx"), "notes.txt"),
            Some(vec![4, 6, 7])
        );
        assert_eq!(match_indices(&compile_query("zzz"), "alpha.txt"), None);
        assert_eq!(
            match_indices(&compile_query(""), "alpha.txt"),
            Some(Vec::new())
        );
    }

    #[test]
    fn match_indices_maps_wildcards_to_literal_and_percent_chars() {
        assert_eq!(
            match_indices(&compile_query("*.TXT"), "Notes.TxT"),
            Some(vec![5, 6, 7, 8])
        );
        assert_eq!(
            match_indices(&compile_query("a%c"), "abc"),
            Some(vec![0, 1, 2])
        );
        assert_eq!(
            match_indices(&compile_query("a%c*"), "axc.txt"),
            Some(vec![0, 1, 2])
        );
        assert_eq!(match_indices(&compile_query("a%c"), "ac"), None);
        assert_eq!(
            match_indices(&compile_query("*"), "notes.txt"),
            Some(Vec::new())
        );
        assert_eq!(
            match_indices(&compile_query("*a*b*c*"), "xxaxbxcxx"),
            Some(vec![2, 4, 6])
        );
        assert_eq!(match_indices(&compile_query("*a*b*c*"), "xxaxcxbxx"), None);
    }

    #[test]
    fn match_indices_ignores_case_and_maps_unicode_characters() {
        assert_eq!(
            match_indices(&compile_query("NOTE"), "Notes.txt"),
            Some(vec![0, 1, 2, 3])
        );
        assert_eq!(match_indices(&compile_query("ä"), "Äpfel"), Some(vec![0]));
        assert_eq!(
            match_indices(&compile_query("txt"), "äöü.txt"),
            Some(vec![4, 5, 6])
        );
        assert_eq!(match_indices(&compile_query("x"), "İx"), Some(vec![1]));
        assert_eq!(match_indices(&compile_query("*Ä"), "xÄ"), Some(vec![1]));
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
