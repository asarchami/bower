//! The glob filter of a pane (R-33).
//!
//! This module matches by hand and uses no dependency. A name holds no
//! slash, so `*` matches every character.

use bower_shared::{BowerError, Entry, ErrorKind};

/// One parsed glob pattern.
///
/// A pattern holds `*`, `?`, and a class. A class is `[abc]`, `[a-z]`, or
/// `[!abc]`. An empty pattern matches every name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glob {
    pattern: String,
    units: Vec<Unit>,
}

impl Glob {
    /// Parse one pattern.
    ///
    /// A class without a closing bracket gives `ErrorKind::Parse`. The parse
    /// runs once, so a keystroke costs no extra work (R-75).
    pub fn parse(pattern: &str) -> Result<Glob, BowerError> {
        let units = parse_units(pattern)?;
        Ok(Glob {
            pattern: pattern.to_string(),
            units,
        })
    }

    /// The text of the pattern, as the user typed it.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// Test one name.
    pub fn is_match(&self, name: &str) -> bool {
        if self.units.is_empty() {
            return true;
        }
        let name: Vec<char> = name.chars().collect();
        match_units(&self.units, &name)
    }

    /// Test the name of one entry.
    pub fn matches(&self, entry: &Entry) -> bool {
        self.is_match(entry.name_lossy().as_ref())
    }

    /// Keep the entries that match. The result keeps the input order.
    pub fn apply<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        entries.iter().filter(|entry| self.matches(entry)).collect()
    }
}

/// One unit of a parsed pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Unit {
    /// A run of any length, including the empty run.
    Star,
    /// One character.
    One,
    /// One fixed character.
    Exact(char),
    /// One character of a set. An inverted set negates the test.
    Class {
        inverted: bool,
        ranges: Vec<(char, char)>,
    },
}

impl Unit {
    /// Test one character.
    fn accepts(&self, c: char) -> bool {
        match self {
            Unit::Star | Unit::One => true,
            Unit::Exact(want) => *want == c,
            Unit::Class { inverted, ranges } => {
                let hit = ranges.iter().any(|&(low, high)| low <= c && c <= high);
                hit != *inverted
            }
        }
    }
}

/// Split one pattern into units.
fn parse_units(pattern: &str) -> Result<Vec<Unit>, BowerError> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut units = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                if units.last() != Some(&Unit::Star) {
                    units.push(Unit::Star);
                }
                i += 1;
            }
            '?' => {
                units.push(Unit::One);
                i += 1;
            }
            '[' => {
                let (unit, next) = parse_class(&chars, i, pattern)?;
                units.push(unit);
                i = next;
            }
            c => {
                units.push(Unit::Exact(c));
                i += 1;
            }
        }
    }
    Ok(units)
}

/// Read one class that starts at `start`. The result gives the next index.
///
/// A `]` directly after `[` or `[!` is a plain character. A `-` at the end of
/// a class is a plain character.
fn parse_class(chars: &[char], start: usize, pattern: &str) -> Result<(Unit, usize), BowerError> {
    let mut i = start + 1;
    let inverted = chars.get(i) == Some(&'!');
    if inverted {
        i += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    while i < chars.len() {
        if chars[i] == ']' && !first {
            return Ok((Unit::Class { inverted, ranges }, i + 1));
        }
        first = false;
        let low = chars[i];
        i += 1;
        let is_range = chars.get(i) == Some(&'-') && chars.get(i + 1).is_some_and(|c| *c != ']');
        if is_range {
            ranges.push((low, chars[i + 1]));
            i += 2;
        } else {
            ranges.push((low, low));
        }
    }
    Err(BowerError::new(
        ErrorKind::Parse,
        format!("the glob pattern {pattern:?} has no closing bracket"),
    ))
}

/// Match one name against the units.
///
/// A `*` keeps its position. When a later unit fails, the match moves the
/// `*` one character forward.
fn match_units(units: &[Unit], name: &[char]) -> bool {
    let mut unit = 0;
    let mut at = 0;
    let mut star: Option<usize> = None;
    let mut star_at = 0;
    while at < name.len() {
        match units.get(unit) {
            Some(Unit::Star) => {
                star = Some(unit);
                star_at = at;
                unit += 1;
            }
            Some(item) if item.accepts(name[at]) => {
                unit += 1;
                at += 1;
            }
            _ => {
                let Some(star_unit) = star else {
                    return false;
                };
                star_at += 1;
                at = star_at;
                unit = star_unit + 1;
            }
        }
    }
    while matches!(units.get(unit), Some(Unit::Star)) {
        unit += 1;
    }
    unit == units.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glob(pattern: &str) -> Glob {
        match Glob::parse(pattern) {
            Ok(glob) => glob,
            Err(error) => panic!("the pattern is valid: {error}"),
        }
    }

    #[test]
    fn star_matches_a_run() {
        let filter = glob("*.txt");
        assert!(filter.is_match("a.txt"));
        assert!(filter.is_match(".txt"));
        assert!(filter.is_match("deep.name.txt"));
        assert!(!filter.is_match("a.txt.bak"));
    }

    #[test]
    fn question_mark_matches_one_character() {
        let filter = glob("a?c");
        assert!(filter.is_match("abc"));
        assert!(!filter.is_match("ac"));
        assert!(!filter.is_match("abbc"));
    }

    #[test]
    fn a_class_matches_one_of_a_set() {
        let filter = glob("file[0-9].txt");
        assert!(filter.is_match("file3.txt"));
        assert!(!filter.is_match("filex.txt"));
        let mixed = glob("[abc]at");
        assert!(mixed.is_match("cat"));
        assert!(!mixed.is_match("hat"));
    }

    #[test]
    fn an_inverted_class_rejects_the_set() {
        let filter = glob("file[!0-9].txt");
        assert!(filter.is_match("filex.txt"));
        assert!(!filter.is_match("file3.txt"));
        let mixed = glob("[!abc]at");
        assert!(mixed.is_match("hat"));
        assert!(!mixed.is_match("cat"));
    }

    #[test]
    fn an_empty_pattern_matches_every_name() {
        let filter = glob("");
        assert!(filter.is_match(""));
        assert!(filter.is_match("anything"));
        let entries = vec![Entry::file("a"), Entry::file("b")];
        assert_eq!(filter.apply(&entries).len(), 2);
    }

    #[test]
    fn a_name_that_does_not_match_drops() {
        let filter = glob("*.rs");
        let entries = vec![Entry::file("main.rs"), Entry::file("main.txt")];
        let kept = filter.apply(&entries);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name_lossy(), "main.rs");
    }

    #[test]
    fn a_class_without_a_bracket_fails_to_parse() {
        let error = Glob::parse("a[b").expect_err("the class has no end");
        assert_eq!(error.kind, ErrorKind::Parse);
        let empty = Glob::parse("a[]").expect_err("the class is empty");
        assert_eq!(empty.kind, ErrorKind::Parse);
    }

    #[test]
    fn a_class_accepts_a_plain_bracket_or_dash() {
        assert!(glob("[]]").is_match("]"));
        assert!(glob("[a-]").is_match("-"));
    }

    #[test]
    fn two_stars_match_the_same_runs() {
        let filter = glob("**a*");
        assert!(filter.is_match("a"));
        assert!(filter.is_match("xay"));
        assert!(!filter.is_match("xy"));
    }
}
