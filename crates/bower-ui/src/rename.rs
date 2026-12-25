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

    /// Replace `find` with `replace` in each staged name (R-7).
    ///
    /// A literal `find` replaces each substring. With `use_regex`, `find` is
    /// a regex-style pattern over `^`, `$`, `.`, `\d`, `\w`, `\s`, groups
    /// `(...)`, and the quantifiers `*`, `+`, and `?`. The replacement reads
    /// `$0` for the whole match and `$N` for capture group `N`.
    ///
    /// An empty `find` makes no change.
    pub fn apply_replace(&mut self, find: &str, replace: &str, use_regex: bool) {
        if find.is_empty() {
            return;
        }
        let regex = use_regex.then(|| RegexPattern::parse(find));
        for row in &mut self.rows {
            row.new = match &regex {
                Some(regex) => regex.replace_all(replace, &row.new),
                None => row.new.replace(find, replace),
            };
        }
    }

    /// Set each staged name from the template (R-7).
    ///
    /// The template reads `{name}`, `{stem}`, `{ext}` (with its dot), `{n}`,
    /// and `{n:0N}` for a zero-padded counter. `{n}` starts at one.
    ///
    /// An empty template makes no change.
    pub fn apply_template(&mut self, template: &str) {
        if template.is_empty() {
            return;
        }
        for (index, row) in self.rows.iter_mut().enumerate() {
            row.new = expand_template(template, &row.old, index + 1);
        }
    }

    /// True when two rows have the same target location (R-7).
    pub fn has_collisions(&self) -> bool {
        for (index, row) in self.rows.iter().enumerate() {
            let target = row.to();
            for other in &self.rows[index + 1..] {
                if (row.changed() || other.changed()) && other.to() == target {
                    return true;
                }
            }
        }
        false
    }
}

/// Split one file name into the stem and the suffix with its dot.
fn split_name(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => name.split_at(stem.len()),
        _ => (name, ""),
    }
}

/// Expand one rename template for one old name and counter value.
fn expand_template(template: &str, old: &str, number: usize) -> String {
    let (stem, ext) = split_name(old);
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '{' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let close = (index + 1..chars.len()).find(|&at| chars[at] == '}');
        let Some(close) = close else {
            out.extend(&chars[index..]);
            break;
        };
        let key: String = chars[index + 1..close].iter().collect();
        match template_key(&key, old, stem, ext, number) {
            Some(text) => out.push_str(&text),
            None => out.extend(&chars[index..=close]),
        }
        index = close + 1;
    }
    out
}

/// The text of one template key, or `None` for an unknown key.
fn template_key(key: &str, old: &str, stem: &str, ext: &str, number: usize) -> Option<String> {
    match key {
        "name" => Some(old.to_string()),
        "stem" => Some(stem.to_string()),
        "ext" => Some(ext.to_string()),
        "n" => Some(number.to_string()),
        _ => {
            let width = key.strip_prefix("n:0")?;
            if width.is_empty() || !width.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let width: usize = width.parse().ok()?;
            Some(format!("{number:0width$}"))
        }
    }
}

/// One capture span in character indexes.
type Captures = Vec<Option<(usize, usize)>>;

/// One atom of a rename regex-style pattern.
enum RegexAtom {
    Literal(char),
    Any,
    Digit,
    Word,
    Space,
    Start,
    End,
    Group(usize, Vec<RegexToken>),
}

/// One atom with its allowed repetition counts.
struct RegexToken {
    atom: RegexAtom,
    min: usize,
    max: Option<usize>,
}

/// A regex-style pattern over `^`, `$`, `.`, `\d`, `\w`, `\s`, groups, and
/// the quantifiers `*`, `+`, and `?`.
struct RegexPattern {
    tokens: Vec<RegexToken>,
    groups: usize,
}

impl RegexPattern {
    /// Parse one pattern. A malformed pattern reads its characters literally.
    fn parse(pattern: &str) -> Self {
        let mut parser = RegexParser {
            chars: pattern.chars().collect(),
            at: 0,
            groups: 0,
        };
        let tokens = parser.sequence(false);
        Self {
            tokens,
            groups: parser.groups,
        }
    }

    /// Replace each match of the pattern in `input`.
    fn replace_all(&self, replace: &str, input: &str) -> String {
        let text: Vec<char> = input.chars().collect();
        let mut out = String::new();
        let mut cursor = 0;
        let mut search = 0;
        while search <= text.len() {
            let Some((start, end, caps)) = self.find(&text, search) else {
                break;
            };
            out.extend(&text[cursor..start]);
            expand_replacement(replace, &text, start, end, &caps, &mut out);
            cursor = end;
            if end == start {
                if start == text.len() {
                    break;
                }
                search = start + 1;
            } else {
                search = end;
            }
        }
        out.extend(&text[cursor..]);
        out
    }

    /// The leftmost match of the pattern at or after `from`.
    fn find(&self, text: &[char], from: usize) -> Option<(usize, usize, Captures)> {
        for start in from..=text.len() {
            let caps: Captures = vec![None; self.groups];
            if let Some((end, caps)) = match_tokens(&self.tokens, text, start, &caps)
                .into_iter()
                .next()
            {
                return Some((start, end, caps));
            }
        }
        None
    }
}

/// The parser of one regex-style pattern.
struct RegexParser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
}

impl RegexParser {
    /// Parse a sequence of atoms up to the end or the closing group.
    fn sequence(&mut self, in_group: bool) -> Vec<RegexToken> {
        let mut tokens = Vec::new();
        while let Some(&character) = self.chars.get(self.at) {
            if character == ')' && in_group {
                self.at += 1;
                break;
            }
            self.at += 1;
            let atom = self.atom(character);
            let (min, max) = self.quantifier();
            tokens.push(RegexToken { atom, min, max });
        }
        tokens
    }

    /// Parse the atom that starts with one character.
    fn atom(&mut self, character: char) -> RegexAtom {
        match character {
            '^' => RegexAtom::Start,
            '$' => RegexAtom::End,
            '.' => RegexAtom::Any,
            '\\' => self.escape(),
            '(' => {
                self.groups += 1;
                let index = self.groups;
                let inner = self.sequence(true);
                RegexAtom::Group(index, inner)
            }
            other => RegexAtom::Literal(other),
        }
    }

    /// Parse the repetition counts that follow one atom.
    fn quantifier(&mut self) -> (usize, Option<usize>) {
        let Some(&next) = self.chars.get(self.at) else {
            return (1, Some(1));
        };
        match next {
            '*' => {
                self.at += 1;
                (0, None)
            }
            '+' => {
                self.at += 1;
                (1, None)
            }
            '?' => {
                self.at += 1;
                (0, Some(1))
            }
            _ => (1, Some(1)),
        }
    }

    /// Parse the atom after one backslash.
    fn escape(&mut self) -> RegexAtom {
        let Some(&character) = self.chars.get(self.at) else {
            return RegexAtom::Literal('\\');
        };
        self.at += 1;
        match character {
            'd' => RegexAtom::Digit,
            'w' => RegexAtom::Word,
            's' => RegexAtom::Space,
            other => RegexAtom::Literal(other),
        }
    }
}

/// Every match of a token sequence from one position, in greedy order.
fn match_tokens(
    tokens: &[RegexToken],
    text: &[char],
    at: usize,
    caps: &Captures,
) -> Vec<(usize, Captures)> {
    let Some((first, rest)) = tokens.split_first() else {
        return vec![(at, caps.clone())];
    };
    let mut out = Vec::new();
    for (next, next_caps) in match_token(first, text, at, caps) {
        out.extend(match_tokens(rest, text, next, &next_caps));
    }
    out
}

/// Every match of one token from one position, in greedy order.
fn match_token(
    token: &RegexToken,
    text: &[char],
    at: usize,
    caps: &Captures,
) -> Vec<(usize, Captures)> {
    let limit = token.max.unwrap_or(text.len().saturating_add(1));
    let mut levels: Vec<Vec<(usize, Captures)>> = vec![vec![(at, caps.clone())]];
    for _ in 0..limit {
        let Some(level) = levels.last() else {
            break;
        };
        let mut next = Vec::new();
        for (pos, state) in level {
            next.extend(match_atom(&token.atom, text, *pos, state));
        }
        if next.is_empty() {
            break;
        }
        levels.push(next);
    }
    let mut out = Vec::new();
    for count in (token.min..levels.len()).rev() {
        if let Some(level) = levels.get(count) {
            out.extend(level.iter().cloned());
        }
    }
    out
}

/// Every match of one atom from one position, in greedy order.
fn match_atom(
    atom: &RegexAtom,
    text: &[char],
    at: usize,
    caps: &Captures,
) -> Vec<(usize, Captures)> {
    match atom {
        RegexAtom::Start => zero_width(at == 0, at, caps),
        RegexAtom::End => zero_width(at == text.len(), at, caps),
        RegexAtom::Any => consume(text.get(at).is_some(), at, caps),
        RegexAtom::Literal(wanted) => consume(text.get(at) == Some(wanted), at, caps),
        RegexAtom::Digit => consume(
            text.get(at).is_some_and(|found| found.is_ascii_digit()),
            at,
            caps,
        ),
        RegexAtom::Word => consume(
            text.get(at)
                .is_some_and(|found| found.is_alphanumeric() || *found == '_'),
            at,
            caps,
        ),
        RegexAtom::Space => consume(
            text.get(at).is_some_and(|found| found.is_whitespace()),
            at,
            caps,
        ),
        RegexAtom::Group(index, inner) => match_group(*index, inner, text, at, caps),
    }
}

/// One zero-width match when `ok` holds.
fn zero_width(ok: bool, at: usize, caps: &Captures) -> Vec<(usize, Captures)> {
    if ok {
        vec![(at, caps.clone())]
    } else {
        Vec::new()
    }
}

/// One one-character match when `ok` holds.
fn consume(ok: bool, at: usize, caps: &Captures) -> Vec<(usize, Captures)> {
    if ok {
        vec![(at + 1, caps.clone())]
    } else {
        Vec::new()
    }
}

/// Every match of one capture group from one position.
fn match_group(
    index: usize,
    inner: &[RegexToken],
    text: &[char],
    at: usize,
    caps: &Captures,
) -> Vec<(usize, Captures)> {
    let mut out = Vec::new();
    for (end, mut next) in match_tokens(inner, text, at, caps) {
        if let Some(slot) = index.checked_sub(1).and_then(|slot| next.get_mut(slot)) {
            *slot = Some((at, end));
        }
        out.push((end, next));
    }
    out
}

/// Append one expanded replacement to `out`.
fn expand_replacement(
    replace: &str,
    text: &[char],
    start: usize,
    end: usize,
    caps: &Captures,
    out: &mut String,
) {
    let chars: Vec<char> = replace.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '$' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let Some(&next) = chars.get(index + 1) else {
            out.push('$');
            break;
        };
        if next == '$' {
            out.push('$');
            index += 2;
            continue;
        }
        if !next.is_ascii_digit() {
            out.push('$');
            index += 1;
            continue;
        }
        let mut digits = String::new();
        while let Some(&digit) = chars.get(index + 1 + digits.len()) {
            if !digit.is_ascii_digit() {
                break;
            }
            digits.push(digit);
        }
        match digits.parse::<usize>() {
            Ok(0) => out.extend(&text[start..end]),
            Ok(number) => {
                if let Some(Some((group_start, group_end))) = caps.get(number - 1) {
                    out.extend(&text[*group_start..*group_end]);
                }
            }
            Err(_) => {}
        }
        index += 1 + digits.len();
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

    #[test]
    fn a_template_counter_expands_name_stem_ext_and_padding() {
        let mut form = form();
        form.apply_template("photo_{n:03}_{stem}{ext}");
        assert_eq!(
            names(&form),
            ["photo_001_a.txt", "photo_002_b.txt", "photo_003_c.txt"]
        );
        assert_eq!(
            form.preview(),
            [
                "a.txt -> photo_001_a.txt",
                "b.txt -> photo_002_b.txt",
                "c.txt -> photo_003_c.txt",
            ]
        );
        form.apply_template("set-{n}-{name}");
        assert_eq!(names(&form), ["set-1-a.txt", "set-2-b.txt", "set-3-c.txt"]);
        form.apply_template("plain");
        assert_eq!(names(&form), ["plain", "plain", "plain"]);
    }

    #[test]
    fn a_literal_replace_changes_each_staged_name() {
        let mut form = form();
        form.apply_replace(".txt", ".md", false);
        assert_eq!(names(&form), ["a.md", "b.md", "c.md"]);
        form.apply_replace("", "x", false);
        form.apply_template("");
        assert_eq!(names(&form), ["a.md", "b.md", "c.md"]);
        assert_eq!(
            form.preview(),
            ["a.txt -> a.md", "b.txt -> b.md", "c.txt -> c.md"]
        );
        assert!(!form.has_collisions(), "distinct names make no collision");
    }

    #[test]
    fn a_regex_style_replace_rewrites_with_capture_groups() {
        let dir = Location::new_local("/tmp/form");
        let rows = ["img_01.jpg", "img_22.jpg"]
            .iter()
            .map(|name| RenameRow {
                from: dir.join(name),
                old: (*name).to_string(),
                new: (*name).to_string(),
            })
            .collect();
        let mut form = RenameForm::new(rows);
        form.apply_replace("^img_(\\d+)\\.jpg$", "photo_$1.jpeg", true);
        assert_eq!(names(&form), ["photo_01.jpeg", "photo_22.jpeg"]);
        form.apply_replace("(photo)_(\\d+)", "$1-$2", true);
        assert_eq!(names(&form), ["photo-01.jpeg", "photo-22.jpeg"]);
    }

    #[test]
    fn collision_detection_flags_two_rows_with_the_same_target() {
        let mut form = form();
        assert!(!form.has_collisions());
        form.set_new("same.txt");
        form.down();
        form.set_new("same.txt");
        assert!(form.has_collisions());
        form.cancel();
        assert!(!form.has_collisions());
        form.up();
        form.set_new("b.txt");
        assert!(
            form.has_collisions(),
            "a changed row that targets the name of a sibling collides"
        );
    }
}
