//! The keymap editor (R-47, R-48, D-31, design section 11).
//!
//! The editor holds one row for each command of the registry. It shows the
//! chord, the command title, and a conflict warning. The buttons `Record`,
//! `Clear`, `Reset`, `Reset all`, and `Save` change a row or write the file.
//! The module holds plain data and pure functions, so a test reads it with no
//! window. The editor is not a second store: it reads `keymap.toml` and writes
//! `keymap.toml` (D-11).

use std::path::Path;

use bower_config::{BindingRow, ConfigError, read_bindings, write_bindings};
use bower_core::{Bindings, Section, catalog, parse_sequence};

/// One drawn row of the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorRow {
    /// The focus section that holds the chord.
    pub section: String,
    /// The command id of the registry.
    pub command: &'static str,
    pub title: String,
    /// The chord that the row holds now. An empty chord means no binding.
    pub chord: String,
    /// The first chord of `Command::default_keys` (D-31).
    pub default_chord: String,
    /// The title of the other command that holds the chord (R-47).
    pub conflict: Option<String>,
}

/// The keymap editor screen (design section 11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapEditor {
    pub rows: Vec<EditorRow>,
    pub cursor: usize,
    pub recording: bool,
}

impl KeymapEditor {
    /// Build one row for each command of the table, in table order.
    ///
    /// The chord comes from `current`, or from the first default chord (D-31).
    pub fn new(current: &[BindingRow]) -> Self {
        let rows = catalog::rows()
            .iter()
            .map(|row| {
                let default_chord = row.chords.first().copied().unwrap_or_default().to_string();
                let chord = current
                    .iter()
                    .find(|entry| entry.section == row.section && name_of(&entry.command) == row.id)
                    .map(|entry| entry.chord.clone())
                    .unwrap_or_else(|| default_chord.clone());
                EditorRow {
                    section: row.section.to_string(),
                    command: row.id,
                    title: row.title.to_string(),
                    chord,
                    default_chord,
                    conflict: None,
                }
            })
            .collect();
        Self {
            rows,
            cursor: 0,
            recording: false,
        }
    }

    /// Set the chord of the cursor row and end the record (R-47).
    ///
    /// The call asks `bindings` for the command that holds the chord in the
    /// same section. That command gives the conflict title, and a free chord
    /// gives no conflict.
    pub fn record(&mut self, chord: &str, bindings: &Bindings) {
        self.recording = false;
        if self.cursor >= self.rows.len() {
            return;
        }
        let row = &self.rows[self.cursor];
        let conflict = holder(bindings, &row.section, chord)
            .filter(|id| *id != row.command)
            .map(title_of);
        let row = &mut self.rows[self.cursor];
        row.chord = chord.to_string();
        row.conflict = conflict;
    }

    /// Put the cursor row in capture mode. The next chord calls `record`.
    pub fn start_record(&mut self) {
        self.recording = true;
    }

    /// Leave the capture mode and keep the old chord.
    pub fn cancel_record(&mut self) {
        self.recording = false;
    }

    /// Drop the chord of the cursor row.
    pub fn clear(&mut self) {
        self.set_chord(String::new());
    }

    /// Give the cursor row its first default chord (D-31).
    pub fn reset(&mut self) {
        let chord = self
            .rows
            .get(self.cursor)
            .map(|row| row.default_chord.clone());
        if let Some(chord) = chord {
            self.set_chord(chord);
        }
    }

    /// Give every row its first default chord (D-31).
    pub fn reset_all(&mut self) {
        for row in &mut self.rows {
            row.chord = row.default_chord.clone();
            row.conflict = None;
        }
    }

    /// Write the rows with a chord into `keymap.toml` and give the new text.
    ///
    /// The call keeps the comments of `text` (D-11). A cleared row gives no
    /// row here, so the file loses its chord.
    pub fn save(&self, text: &str, path: &Path) -> Result<String, ConfigError> {
        let current = read_bindings(text, path).unwrap_or_else(|_| Vec::new());
        let rows: Vec<BindingRow> = self
            .rows
            .iter()
            .filter(|row| !row.chord.is_empty())
            .map(|row| BindingRow {
                section: row.section.clone(),
                chord: row.chord.clone(),
                command: value_of(&current, row),
            })
            .collect();
        write_bindings(text, path, &rows)
    }

    /// Move the cursor one row down and wrap at the last row.
    pub fn down(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor + 1) % self.rows.len();
    }

    /// Move the cursor one row up and wrap at the first row.
    pub fn up(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor + self.rows.len() - 1) % self.rows.len();
    }

    /// Give the cursor row a new chord. The old conflict no longer applies.
    fn set_chord(&mut self, chord: String) {
        if let Some(row) = self.rows.get_mut(self.cursor) {
            row.chord = chord;
            row.conflict = None;
        }
    }
}

/// The command id of a value. A value may hold one argument, for `tab:select`.
fn name_of(value: &str) -> &str {
    value.split_whitespace().next().unwrap_or_default()
}

/// The command that holds `chord` in `section`, or `None` for a free chord.
fn holder(bindings: &Bindings, section: &str, chord: &str) -> Option<&'static str> {
    let section = Section::from_name(section)?;
    let sequence = parse_sequence(chord).ok()?;
    bindings
        .lookup(section, &sequence)
        .map(|command| command.as_str())
}

/// The title of a command id, for a conflict warning (R-47).
fn title_of(id: &str) -> String {
    catalog::rows()
        .iter()
        .find(|row| row.id == id)
        .map(|row| row.title.to_string())
        .unwrap_or_else(|| id.to_string())
}

/// The value text of one row.
///
/// The call keeps the argument of an entry that the file holds, so a save of
/// the value `tab:select 1` writes one argument (R-43).
fn value_of(current: &[BindingRow], row: &EditorRow) -> String {
    current
        .iter()
        .find(|entry| {
            entry.section == row.section
                && entry.chord == row.chord
                && name_of(&entry.command) == row.command
        })
        .map(|entry| entry.command.clone())
        .unwrap_or_else(|| row.command.to_string())
}

#[cfg(test)]
mod tests {
    use bower_config::Keymap;
    use bower_config::defaults::KEYMAP_TEXT;
    use bower_core::{CmdCtx, Command, CommandId, Group, Outcome, Registry, build_keymap};

    use super::*;

    fn path() -> &'static Path {
        Path::new("/tmp/keymap.toml")
    }

    fn editor() -> KeymapEditor {
        let current = read_bindings(KEYMAP_TEXT, path()).expect("the default text parses");
        KeymapEditor::new(&current)
    }

    fn index_of(editor: &KeymapEditor, id: &str) -> usize {
        editor
            .rows
            .iter()
            .position(|row| row.command == id)
            .unwrap_or_else(|| panic!("the editor holds no row for {id}"))
    }

    fn binding(section: &str, chord: &str, command: &str) -> BindingRow {
        BindingRow {
            section: section.to_string(),
            chord: chord.to_string(),
            command: command.to_string(),
        }
    }

    /// One command with a fixed id and fixed chord text.
    struct Fake {
        id: CommandId,
        keys: &'static [&'static str],
    }

    impl Command for Fake {
        fn id(&self) -> CommandId {
            self.id
        }

        fn title(&self) -> &'static str {
            "Fake"
        }

        fn group(&self) -> Group {
            Group::View
        }

        fn default_keys(&self) -> &'static [&'static str] {
            self.keys
        }

        fn run(&self, _cx: &mut CmdCtx) -> Outcome {
            Outcome::Handled
        }
    }

    /// The bindings of two commands, for the conflict check.
    fn bindings() -> Bindings {
        let mut registry = Registry::new();
        for (id, keys) in [
            ("sidebar:toggle", &["Ctrl+b"][..]),
            ("preview:toggle", &["Ctrl+p"][..]),
        ] {
            registry
                .add(Box::new(Fake {
                    id: CommandId(id),
                    keys,
                }))
                .expect("the id is free");
        }
        build_keymap(&Keymap::default(), &registry, "\\").expect("the keymap builds")
    }

    #[test]
    fn a_new_editor_holds_one_row_for_each_command() {
        let editor = editor();
        assert_eq!(editor.rows.len(), catalog::rows().len());
        assert_eq!(editor.rows[0].command, catalog::rows()[0].id);
        assert_eq!(editor.cursor, 0);
        assert!(!editor.recording);
    }

    #[test]
    fn a_row_holds_the_current_chord_and_the_default_chord() {
        let editor = editor();
        let row = &editor.rows[index_of(&editor, "view:split-v")];
        assert_eq!(row.section, "mgr");
        assert_eq!(row.chord, "Ctrl+w p v");
        assert_eq!(row.default_chord, "Ctrl+w p v");
        assert_eq!(row.conflict, None);
    }

    #[test]
    fn a_row_without_a_current_chord_holds_the_default_chord() {
        let editor = editor();
        let row = &editor.rows[index_of(&editor, "file:create-dir")];
        assert_eq!(row.chord, "md");
        assert_eq!(row.default_chord, "md");
    }

    #[test]
    fn a_recorded_chord_lands_in_the_keymap_file() {
        let mut editor = editor();
        editor.cursor = index_of(&editor, "focus:up");
        editor.start_record();
        editor.record("Ctrl+w y", &bindings());
        assert!(!editor.recording);
        assert_eq!(editor.rows[editor.cursor].chord, "Ctrl+w y");
        let text = editor.save(KEYMAP_TEXT, path()).expect("the save works");
        let rows = read_bindings(&text, path()).expect("the new text parses");
        assert!(
            rows.contains(&binding("mgr", "Ctrl+w y", "focus:up")),
            "{text}"
        );
        Keymap::from_text(path(), &text).expect("the keymap loads");
    }

    #[test]
    fn a_conflict_names_the_command_that_holds_the_chord() {
        let mut editor = editor();
        editor.cursor = index_of(&editor, "preview:toggle");
        editor.record("Ctrl+b", &bindings());
        let row = &editor.rows[editor.cursor];
        assert_eq!(row.chord, "Ctrl+b");
        assert_eq!(row.conflict.as_deref(), Some("Toggle sidebar"));
    }

    #[test]
    fn a_free_chord_answers_no_conflict() {
        let mut editor = editor();
        editor.cursor = index_of(&editor, "preview:toggle");
        editor.record("Ctrl+w y", &bindings());
        assert_eq!(editor.rows[editor.cursor].conflict, None);
    }

    #[test]
    fn a_cancel_ends_the_record_and_keeps_the_chord() {
        let mut editor = editor();
        editor.cursor = index_of(&editor, "focus:up");
        let before = editor.rows[editor.cursor].chord.clone();
        editor.start_record();
        editor.cancel_record();
        assert!(!editor.recording);
        assert_eq!(editor.rows[editor.cursor].chord, before);
    }

    #[test]
    fn a_reset_answers_the_default_chord() {
        let mut editor = editor();
        editor.cursor = index_of(&editor, "view:split-v");
        editor.record("Ctrl+w y", &bindings());
        editor.reset();
        assert_eq!(editor.rows[editor.cursor].chord, "Ctrl+w p v");
    }

    #[test]
    fn a_reset_all_answers_every_default_chord() {
        let mut editor = editor();
        editor.record("z", &bindings());
        editor.reset_all();
        assert!(editor.rows.iter().all(|row| row.chord == row.default_chord));
    }

    #[test]
    fn a_clear_drops_the_chord_from_the_written_rows() {
        let mut editor = editor();
        editor.cursor = index_of(&editor, "sidebar:toggle");
        editor.clear();
        assert_eq!(editor.rows[editor.cursor].chord, "");
        let text = editor.save(KEYMAP_TEXT, path()).expect("the save works");
        let rows = read_bindings(&text, path()).expect("the new text parses");
        assert!(
            !rows.iter().any(|row| row.command == "sidebar:toggle"),
            "{text}"
        );
    }

    #[test]
    fn a_save_keeps_the_comment_of_the_text() {
        let text = "# the keymap of Ada\n[mgr]\n\"j\" = \"cursor:down\"\n";
        let current = read_bindings(text, path()).expect("the text parses");
        let mut editor = KeymapEditor::new(&current);
        editor.cursor = index_of(&editor, "view:split-v");
        editor.record("Ctrl+w y", &bindings());
        let written = editor.save(text, path()).expect("the save works");
        assert!(written.contains("# the keymap of Ada"), "{written}");
        Keymap::from_text(path(), &written).expect("the keymap loads");
    }

    #[test]
    fn a_save_keeps_the_argument_of_a_value() {
        let text = editor().save(KEYMAP_TEXT, path()).expect("the save works");
        let rows = read_bindings(&text, path()).expect("the new text parses");
        assert!(
            rows.contains(&binding("tab", "1", "tab:select 1")),
            "{text}"
        );
    }

    #[test]
    fn a_save_of_an_empty_text_makes_the_mgr_table() {
        let text = editor().save("", path()).expect("the save works");
        let keymap = Keymap::from_text(path(), &text).expect("the keymap loads");
        assert!(keymap.section("mgr").is_some_and(|mgr| !mgr.is_empty()));
    }

    #[test]
    fn a_down_and_an_up_wrap() {
        let mut editor = editor();
        let last = editor.rows.len() - 1;
        editor.cursor = last;
        editor.down();
        assert_eq!(editor.cursor, 0);
        editor.up();
        assert_eq!(editor.cursor, last);
    }
}
