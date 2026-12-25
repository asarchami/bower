//! The palette input rows: the typed row, the confirm row, and the conflict
//! row (R-27, AG-1, R-70).
//!
//! A command returns `Outcome::NeedsInput`, and the view draws the row in the
//! palette. A row carries no gpui call, so a test reads it as plain data.

use bower_config::ConfirmDelete;
use bower_core::{InputSpec, Outcome};

/// The size above which `ConfirmDelete::Big` asks for a confirm.
///
/// This value is a decision of wave 4. `config.toml` holds no threshold key.
pub const BIG_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The shape of one input row.
pub enum InputKind {
    /// A typed line. `Enter` runs the command with the text.
    Text,
    /// The delete question with the answers `yes` and `no` (R-27).
    Confirm,
    /// A conflict with the four answers of R-27 and DR-9.
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One answer of a choice row.
pub struct InputChoice {
    /// The visible text of the answer.
    pub label: String,
    /// The command value of the answer.
    pub value: String,
}

impl InputChoice {
    /// One answer. The value is the label with each space changed to `-`.
    fn from_label(label: &str) -> Self {
        Self {
            label: label.to_string(),
            value: label.replace(' ', "-"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One palette input row.
pub struct InputRow {
    /// The shape of the row.
    pub kind: InputKind,
    /// The question of the row.
    pub prompt: String,
    /// The typed text of the row.
    pub value: String,
    /// The answers of a choice row.
    pub choices: Vec<InputChoice>,
}

impl InputRow {
    /// True for a row that takes a choice, and false for a typed row.
    pub fn is_choice(&self) -> bool {
        matches!(self.kind, InputKind::Confirm | InputKind::Conflict)
    }
}

/// One row that lists answers and takes no typed text.
fn choice_row(kind: InputKind, prompt: &str, labels: &[&str]) -> InputRow {
    InputRow {
        kind,
        prompt: prompt.to_string(),
        value: String::new(),
        choices: labels
            .iter()
            .map(|label| InputChoice::from_label(label))
            .collect(),
    }
}

/// The confirm row of `file:delete` (R-27).
///
/// `Never` gives no row, `Always` gives the row, and `Big` gives the row at or
/// above `BIG_BYTES`.
pub fn confirm_row(policy: ConfirmDelete, bytes: u64) -> Option<InputRow> {
    let ask = match policy {
        ConfirmDelete::Never => false,
        ConfirmDelete::Always => true,
        ConfirmDelete::Big => bytes >= BIG_BYTES,
    };
    if !ask {
        return None;
    }
    Some(choice_row(
        InputKind::Confirm,
        "Delete these entries?",
        &["yes", "no"],
    ))
}

/// The conflict row of a copy, a move, or a drop (R-27, DR-9).
pub fn conflict_row() -> InputRow {
    choice_row(
        InputKind::Conflict,
        "The target holds an entry with this name",
        &["replace", "keep both", "skip", "ask each"],
    )
}

/// A row from the spec that a command returns in `Outcome::NeedsInput`.
///
/// The row takes the prompt and the initial text of the spec. A choice row
/// gets its answers from `confirm_row` or from `conflict_row`.
pub fn from_spec(spec: &InputSpec, kind: InputKind) -> InputRow {
    InputRow {
        kind,
        prompt: spec.prompt.clone(),
        value: spec.initial.clone(),
        choices: Vec::new(),
    }
}

/// The outcome that `Enter` gives for one row.
///
/// A typed row carries the text to the command. A choice row takes a choice
/// and no text, so `Enter` rejects the typed text.
pub fn to_outcome(row: &InputRow, typed: &str) -> Outcome {
    if row.is_choice() {
        return Outcome::Rejected("a choice row takes no typed text".to_string());
    }
    Outcome::NeedsInput(InputSpec::with_initial(row.prompt.clone(), typed))
}

/// Apply one editing key to a typed input row (R-70).
///
/// The helper is pure. It returns the new text and caret position, or `None`
/// when the key is not a text edit key.
pub(crate) fn edit_text(text: &str, cursor: usize, key: &str) -> Option<(String, usize)> {
    match key {
        "Left" => Some((text.to_string(), cursor.saturating_sub(1))),
        "Right" => {
            let len = text.chars().count();
            Some((text.to_string(), (cursor + 1).min(len)))
        }
        "Home" => Some((text.to_string(), 0)),
        "End" => Some((text.to_string(), text.chars().count())),
        "Backspace" => Some(backspace_text(text, cursor)),
        "Delete" => Some(delete_text(text, cursor)),
        other if other.chars().count() == 1 => Some(insert_text(text, cursor, other)),
        _ => None,
    }
}

/// Insert one pasted text at the caret (R-70).
///
/// The helper is pure. It returns the new text and caret position.
pub(crate) fn insert_pasted(text: &str, cursor: usize, pasted: &str) -> (String, usize) {
    let mut chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let inserted: Vec<char> = pasted.chars().collect();
    let count = inserted.len();
    chars.splice(cursor..cursor, inserted);
    (chars.into_iter().collect(), cursor + count)
}

/// Remove the character before the caret (R-70).
fn backspace_text(text: &str, cursor: usize) -> (String, usize) {
    let mut chars: Vec<char> = text.chars().collect();
    let clamped = cursor.min(chars.len());
    if clamped == 0 {
        return (text.to_string(), cursor);
    }
    chars.remove(clamped - 1);
    (chars.into_iter().collect(), clamped - 1)
}

/// Remove the character at the caret (R-70).
fn delete_text(text: &str, cursor: usize) -> (String, usize) {
    let mut chars: Vec<char> = text.chars().collect();
    let clamped = cursor.min(chars.len());
    if clamped < chars.len() {
        chars.remove(clamped);
        return (chars.into_iter().collect(), clamped);
    }
    (text.to_string(), cursor)
}

/// Insert one typed character at the caret (R-70).
fn insert_text(text: &str, cursor: usize, key: &str) -> (String, usize) {
    let mut chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let Some(ch) = key.chars().next() else {
        return (text.to_string(), cursor);
    };
    chars.insert(cursor, ch);
    (chars.into_iter().collect(), cursor + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(row: &InputRow) -> Vec<&str> {
        row.choices
            .iter()
            .map(|choice| choice.label.as_str())
            .collect()
    }

    fn values(row: &InputRow) -> Vec<&str> {
        row.choices
            .iter()
            .map(|choice| choice.value.as_str())
            .collect()
    }

    #[test]
    fn a_never_policy_skips_the_row() {
        assert!(confirm_row(ConfirmDelete::Never, 4 * BIG_BYTES).is_none());
    }

    #[test]
    fn an_always_policy_shows_a_row_with_two_choices() {
        let row = confirm_row(ConfirmDelete::Always, 0).expect("a row");
        assert_eq!(row.kind, InputKind::Confirm);
        assert_eq!(row.prompt, "Delete these entries?");
        assert!(row.is_choice());
        assert_eq!(labels(&row), ["yes", "no"]);
        assert_eq!(values(&row), ["yes", "no"]);
    }

    #[test]
    fn a_big_policy_asks_at_the_threshold() {
        assert!(confirm_row(ConfirmDelete::Big, BIG_BYTES - 1).is_none());
        let row = confirm_row(ConfirmDelete::Big, BIG_BYTES).expect("a row");
        assert_eq!(row.kind, InputKind::Confirm);
        assert_eq!(row.choices.len(), 2);
    }

    #[test]
    fn a_conflict_row_holds_the_four_answers_of_r27() {
        let row = conflict_row();
        assert_eq!(row.kind, InputKind::Conflict);
        assert_eq!(row.prompt, "The target holds an entry with this name");
        assert!(row.is_choice());
        assert_eq!(labels(&row), ["replace", "keep both", "skip", "ask each"]);
        assert_eq!(values(&row), ["replace", "keep-both", "skip", "ask-each"]);
    }

    #[test]
    fn from_spec_copies_the_prompt_and_the_initial_text() {
        let spec = InputSpec::with_initial("New name", "old.txt");
        let row = from_spec(&spec, InputKind::Text);
        assert_eq!(row.kind, InputKind::Text);
        assert_eq!(row.prompt, "New name");
        assert_eq!(row.value, "old.txt");
        assert!(row.choices.is_empty());
        assert!(!row.is_choice());
    }

    #[test]
    fn to_outcome_returns_the_two_shapes() {
        let text = from_spec(&InputSpec::with_initial("New name", ""), InputKind::Text);
        assert_eq!(
            to_outcome(&text, "new.txt"),
            Outcome::NeedsInput(InputSpec::with_initial("New name", "new.txt"))
        );
        let conflict = conflict_row();
        assert_eq!(
            to_outcome(&conflict, "yes"),
            Outcome::Rejected("a choice row takes no typed text".to_string())
        );
    }
}
