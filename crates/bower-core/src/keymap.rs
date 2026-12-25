//! The keymap loader (R-50, R-76, design section 9).
//!
//! The loader reads `keymap.toml` over `Command::default_keys`. It holds one
//! trie for each focus section. It expands `<leader>` before the parse, and it
//! checks a duplicate on the expanded chord (D-23, R-76).

use std::collections::BTreeMap;
use std::fmt;

use bower_config::Keymap;

use crate::chord::{Chord, Sequence, Trie, expand_leader, parse_sequence};
use crate::command::CommandId;
use crate::registry::Registry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
/// One focus context with its own bindings (R-50, design section 9.1).
pub enum Section {
    Mgr,
    Sidebar,
    Tab,
    Task,
    Drag,
    Input,
    Keymap,
    /// The preview panel. The default `keymap.toml` names this section.
    Preview,
}

impl Section {
    /// The name and value of every focus section, in design order.
    const ALL: [(Section, &'static str); 8] = [
        (Section::Mgr, "mgr"),
        (Section::Sidebar, "sidebar"),
        (Section::Tab, "tab"),
        (Section::Task, "task"),
        (Section::Drag, "drag"),
        (Section::Input, "input"),
        (Section::Keymap, "keymap"),
        (Section::Preview, "preview"),
    ];

    /// Read one section name of a `keymap.toml` table.
    pub fn from_name(name: &str) -> Option<Section> {
        Self::ALL
            .iter()
            .find(|(_, text)| *text == name)
            .map(|(section, _)| *section)
    }

    /// The name of the section in `keymap.toml`.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(section, _)| *section == self)
            .map(|(_, text)| *text)
            .expect("every section holds one name")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The reason that a keymap does not load.
pub enum KeymapError {
    UnknownSection(String),
    DuplicateChord {
        section: Section,
        chord: String,
        first: CommandId,
        second: CommandId,
    },
    UnknownCommand {
        section: Section,
        chord: String,
        id: String,
    },
    BadChord {
        section: Section,
        chord: String,
        reason: String,
    },
    /// The two tables of `Section` disagree. That is a fault in this file.
    BadSection,
}

impl fmt::Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeymapError::UnknownSection(name) => {
                write!(f, "keymap.toml holds the unknown section {name:?}")
            }
            KeymapError::DuplicateChord {
                section,
                chord,
                first,
                second,
            } => write!(
                f,
                "the chord {chord} in [{name}] calls {first} and {second}",
                name = section.name()
            ),
            KeymapError::UnknownCommand { section, chord, id } => write!(
                f,
                "the chord {chord} in [{name}] calls the unknown command {id}",
                name = section.name()
            ),
            KeymapError::BadChord {
                section,
                chord,
                reason,
            } => write!(
                f,
                "the chord {chord} in [{name}] does not parse: {reason}",
                name = section.name()
            ),
            KeymapError::BadSection => f.write_str("a keymap section name does not match its name"),
        }
    }
}

impl std::error::Error for KeymapError {}

/// One binding key. `Sequence` holds no `Ord`, so the loader keys on chords.
type ChordKey = Vec<Chord>;

/// The rows of a keymap, keyed by section and then by chord.
type SectionRows = BTreeMap<Section, BTreeMap<ChordKey, CommandId>>;

#[derive(Debug, Default)]
/// The bindings of every section, with the warnings of the merge (R-47).
pub struct Bindings {
    sections: BTreeMap<Section, Trie>,
    warnings: Vec<String>,
}

impl Bindings {
    /// The trie of one section, if the keymap holds it.
    pub fn trie(&self, section: Section) -> Option<&Trie> {
        self.sections.get(&section)
    }

    /// The warnings of the merge. A shadow warning names both command ids,
    /// and a removed id warning names the replacement (C-18).
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The command at an exact chord sequence.
    pub fn lookup(&self, section: Section, sequence: &Sequence) -> Option<CommandId> {
        self.sections.get(&section)?.lookup(sequence)
    }

    /// True when the sequence is a prefix of a longer binding.
    pub fn is_prefix(&self, section: Section, sequence: &Sequence) -> bool {
        self.sections
            .get(&section)
            .is_some_and(|trie| trie.is_prefix(sequence))
    }

    /// The first live chord text of one command across the sections.
    ///
    /// The lookup checks `Mgr` first, then `Sidebar`, then the remaining
    /// sections in design order (R-181).
    pub fn shortcut_for(&self, id: CommandId) -> Option<String> {
        let preferred = [Section::Mgr, Section::Sidebar];
        let rest = Section::ALL
            .iter()
            .map(|(section, _)| *section)
            .filter(|section| !preferred.contains(section));
        preferred
            .into_iter()
            .chain(rest)
            .filter_map(|section| self.sections.get(&section))
            .find_map(|trie| trie.first_sequence(id))
            .map(|sequence| sequence.to_string())
    }

    /// The next chords below one prefix, with the command of each.
    pub fn children(&self, section: Section, prefix: &[Chord]) -> Vec<(Chord, Option<CommandId>)> {
        match self.sections.get(&section) {
            Some(trie) => trie.children(prefix),
            None => Vec::new(),
        }
    }
}

/// Build the bindings: the defaults first, then the user rows (design 9).
pub fn build(file: &Keymap, commands: &Registry, leader: &str) -> Result<Bindings, KeymapError> {
    let defaults = default_rows(commands, leader)?;
    let (user, removed) = user_rows(file, commands, leader)?;

    let mut warnings = removed;
    let mut rows = defaults.clone();
    for (section, section_rows) in user {
        let all = rows.entry(section).or_default();
        for (chord, id) in section_rows {
            if let Some(previous) = defaults.get(&section).and_then(|held| held.get(&chord))
                && *previous != id
            {
                warnings.push(format!(
                    "the chord {text} in [{name}] replaces {previous} from the default keymap and calls {id}",
                    text = text_of(&chord),
                    name = section.name(),
                ));
            }
            all.insert(chord, id);
        }
    }

    let mut sections = BTreeMap::new();
    for (section, section_rows) in rows {
        let mut trie = Trie::new();
        for (chord, id) in section_rows {
            let sequence = Sequence(chord.clone().into_boxed_slice());
            trie.insert(&sequence, id)
                .map_err(|error| KeymapError::BadChord {
                    section,
                    chord: text_of(&chord),
                    reason: error.message,
                })?;
        }
        sections.insert(section, trie);
    }
    Ok(Bindings { sections, warnings })
}

/// The default binding of each command, in the section of design 9.1.
fn default_rows(commands: &Registry, leader: &str) -> Result<SectionRows, KeymapError> {
    let mut rows: SectionRows = BTreeMap::new();
    for command in commands.iter() {
        let id = command.id();
        for text in command.default_keys() {
            let own = section_of(id);
            let sequence = read_sequence(text, leader, own)?;
            // A `Ctrl+w` form works from a pane, so it lives in `mgr`.
            let section = if leads_with_ctrl_w(&sequence) {
                Section::Mgr
            } else {
                own
            };
            let chord = sequence.chords().to_vec();
            insert_row(&mut rows, section, ChordRow { chord, id })?;
        }
    }
    Ok(rows)
}

/// One chord row for `insert_row`.
struct ChordRow {
    chord: ChordKey,
    id: CommandId,
}

/// Add one chord row and reject a chord that another command holds.
fn insert_row(rows: &mut SectionRows, section: Section, row: ChordRow) -> Result<(), KeymapError> {
    let section_rows = rows.entry(section).or_default();
    if let Some(held) = section_rows.get(&row.chord) {
        return Err(KeymapError::DuplicateChord {
            section,
            chord: text_of(&row.chord),
            first: *held,
            second: row.id,
        });
    }
    section_rows.insert(row.chord, row.id);
    Ok(())
}

/// The command ids that left the registry, with the replacement of each one
/// (C-18, R-96, R-130, D-96).
const REMOVED_IDS: &[(&str, &str)] = &[
    ("file:copy", "file:yank"),
    ("file:move", "file:cut"),
    ("file:delete", "file:trash"),
    ("preview:toggle", "preview:open"),
    ("app:command-line", "app:palette"),
    ("file:copy-uri", "file:copy-path"),
];

/// The user rows of the file. A value may hold an argument after the id.
///
/// `Keymap` holds a `BTreeMap`, so the rows read in map order. The second
/// value holds one warning for each removed id that the file names (C-18).
fn user_rows(
    file: &Keymap,
    commands: &Registry,
    leader: &str,
) -> Result<(SectionRows, Vec<String>), KeymapError> {
    let known = commands.ids();
    let mut rows: SectionRows = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut warned: Vec<&str> = Vec::new();
    for (name, section_rows) in &file.sections {
        let Some(section) = Section::from_name(name) else {
            return Err(KeymapError::UnknownSection(name.clone()));
        };
        if section.name() != name {
            return Err(KeymapError::BadSection);
        }
        for (text, value) in section_rows {
            // `tab:select 1` names the id `tab:select` and one argument.
            let wanted = value.split_whitespace().next().unwrap_or("");
            // A removed id warns once and keeps the default chord (C-18).
            if let Some((_, replacement)) = REMOVED_IDS.iter().find(|(id, _)| *id == wanted) {
                if !warned.contains(&wanted) {
                    warned.push(wanted);
                    warnings.push(format!(
                        "the chord {text} in [{name}] names the removed command {wanted}, so it keeps the default chord, use {replacement}",
                        name = section.name(),
                    ));
                }
                continue;
            }
            let Some(found) = known.iter().find(|id| **id == wanted) else {
                return Err(KeymapError::UnknownCommand {
                    section,
                    chord: text.clone(),
                    id: wanted.to_string(),
                });
            };
            let id = CommandId(found);
            let sequence = read_sequence(text, leader, section)?;
            let chord = sequence.chords().to_vec();
            insert_row(&mut rows, section, ChordRow { chord, id })?;
        }
    }
    Ok((rows, warnings))
}

/// The command ids whose default chords live in a fixed section (design 9.1).
///
/// Design 9.1 puts these rows in `mgr`, though their area differs. The
/// `preview:open` row sits in `mgr` too, because `l` must reach the command
/// from a focused pane (R-97, D-80).
const FIXED_SECTIONS: &[(&str, Section)] = &[
    ("sidebar:toggle", Section::Mgr),
    ("sidebar:favorite-add", Section::Mgr),
    ("tab:new", Section::Mgr),
    ("tab:next", Section::Mgr),
    ("tab:prev", Section::Mgr),
    ("tab:select", Section::Mgr),
    ("input:context-menu", Section::Mgr),
    ("preview:open", Section::Mgr),
    ("task:list", Section::Mgr),
    ("task:cancel", Section::Task),
    ("file:keymap-reset", Section::Keymap),
    ("file:keymap-reset-all", Section::Keymap),
    ("app:open-config", Section::Keymap),
];

/// The section of each command area (design 9.1).
const AREA_SECTIONS: &[(&str, Section)] = &[
    ("sidebar", Section::Sidebar),
    ("tab", Section::Tab),
    ("task", Section::Task),
    ("drag", Section::Drag),
    ("input", Section::Input),
    ("preview", Section::Preview),
];

/// The section that holds the default chords of one command (design 9.1).
fn section_of(id: CommandId) -> Section {
    let name = id.as_str();
    if let Some((_, section)) = FIXED_SECTIONS.iter().find(|(text, _)| *text == name) {
        return *section;
    }
    let area = id.area();
    AREA_SECTIONS
        .iter()
        .find(|(text, _)| *text == area)
        .map(|(_, section)| *section)
        .unwrap_or(Section::Mgr)
}

/// True when the first chord is `Ctrl+w`.
fn leads_with_ctrl_w(sequence: &Sequence) -> bool {
    match sequence.chords().first() {
        Some(chord) => {
            chord.mods.ctrl
                && !chord.mods.alt
                && !chord.mods.shift
                && !chord.mods.sup
                && chord.key.as_str() == "w"
        }
        None => false,
    }
}

/// Read one chord text after the leader expands (R-76).
fn read_sequence(text: &str, leader: &str, section: Section) -> Result<Sequence, KeymapError> {
    let expanded = expand_leader(text, leader);
    parse_sequence(&expanded).map_err(|error| KeymapError::BadChord {
        section,
        chord: text.to_string(),
        reason: error.to_string(),
    })
}

/// The text of one binding key, for a message.
fn text_of(chords: &[Chord]) -> String {
    chords
        .iter()
        .map(|chord| chord.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::command::{CmdCtx, Command, Group, Outcome};

    /// One command with fixed default keys.
    struct Fixed {
        id: CommandId,
        keys: &'static [&'static str],
    }

    impl Command for Fixed {
        fn id(&self) -> CommandId {
            self.id
        }

        fn title(&self) -> &'static str {
            "Fixed"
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

    fn fixed(id: &'static str, keys: &'static [&'static str]) -> Box<dyn Command> {
        Box::new(Fixed {
            id: CommandId(id),
            keys,
        })
    }

    /// `sidebar:toggle` with `Ctrl+b`, and `view:split-v` with `Ctrl+w v`.
    fn registry() -> Registry {
        let mut registry = Registry::new();
        registry.add(fixed("sidebar:toggle", &["Ctrl+b"])).unwrap();
        registry.add(fixed("view:split-v", &["Ctrl+w v"])).unwrap();
        registry
    }

    fn empty() -> Keymap {
        Keymap::default()
    }

    fn keymap(path: &str, text: &str) -> Keymap {
        Keymap::from_text(Path::new(path), text).unwrap()
    }

    fn sequence(text: &str) -> Sequence {
        parse_sequence(text).unwrap()
    }

    #[test]
    fn the_defaults_land_in_their_sections() {
        let bindings = build(&empty(), &registry(), "\\").unwrap();
        assert_eq!(
            bindings.lookup(Section::Mgr, &sequence("Ctrl+w v")),
            Some(CommandId("view:split-v"))
        );
        assert!(bindings.warnings().is_empty());
    }

    #[test]
    fn the_leader_expands_before_the_parse() {
        let mut registry = registry();
        registry
            .add(fixed("app:keymap-editor", &["<leader>e"]))
            .unwrap();
        let bindings = build(&empty(), &registry, "\\").unwrap();
        assert_eq!(
            bindings.lookup(Section::Mgr, &sequence("\\ e")),
            Some(CommandId("app:keymap-editor"))
        );
        // The trie holds the expanded chord, so `<leader>e` names no key.
        assert!(
            bindings
                .lookup(Section::Mgr, &sequence("<leader>e"))
                .is_none()
        );
    }

    #[test]
    fn one_chord_bound_twice_in_a_section_fails() {
        let text = "[mgr]\n\"C-b\" = \"sidebar:toggle\"\n\"Ctrl+b\" = \"sidebar:toggle\"\n";
        let error = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap_err();
        let message = error.to_string();
        assert!(
            matches!(error, KeymapError::DuplicateChord { section, .. } if section == Section::Mgr)
        );
        assert!(message.contains("mgr"));
        assert!(message.contains("sidebar:toggle"));
    }

    #[test]
    fn an_unknown_command_id_fails() {
        let text = "[mgr]\n\"C-x\" = \"no:such\"\n";
        let error = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap_err();
        assert_eq!(
            error,
            KeymapError::UnknownCommand {
                section: Section::Mgr,
                chord: "C-x".into(),
                id: "no:such".into(),
            }
        );
    }

    #[test]
    fn an_old_preview_toggle_row_warns_once() {
        let text = "[mgr]\n\"C-p\" = \"preview:toggle\"\n";
        let bindings = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap();
        assert_eq!(bindings.warnings().len(), 1);
        let warning = &bindings.warnings()[0];
        assert!(warning.contains("preview:toggle"));
        assert!(warning.contains("preview:open"));
        // The old key runs no command, because no default holds it (C-18).
        assert!(bindings.lookup(Section::Mgr, &sequence("Ctrl+p")).is_none());
    }

    #[test]
    fn an_old_file_delete_row_warns_and_keeps_the_default() {
        let mut registry = registry();
        registry.add(fixed("file:trash", &["d", "D"])).unwrap();
        let text = "[mgr]\n\"D\" = \"file:delete\"\n";
        let bindings = build(&keymap("/tmp/keymap.toml", text), &registry, "\\").unwrap();
        assert_eq!(bindings.warnings().len(), 1);
        let warning = &bindings.warnings()[0];
        assert!(warning.contains("file:delete"));
        assert!(warning.contains("file:trash"));
        // The default row stays, so `D` runs `file:trash` (R-130, D-96).
        assert_eq!(
            bindings.lookup(Section::Mgr, &sequence("D")),
            Some(CommandId("file:trash"))
        );
    }

    #[test]
    fn an_unknown_section_name_fails() {
        let text = "[nope]\n\"C-x\" = \"sidebar:toggle\"\n";
        let error = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap_err();
        assert_eq!(error, KeymapError::UnknownSection("nope".into()));
    }

    #[test]
    fn a_user_row_replaces_a_default_row() {
        let before = build(&empty(), &registry(), "\\").unwrap();
        let text = "[mgr]\n\"C-b\" = \"view:split-v\"\n";
        let after = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap();
        assert_eq!(
            after.lookup(Section::Mgr, &sequence("Ctrl+b")),
            Some(CommandId("view:split-v"))
        );
        assert_eq!(
            after.trie(Section::Mgr).unwrap().len(),
            before.trie(Section::Mgr).unwrap().len()
        );
        // The row shadows the default command, so the loader warns (R-47).
        assert_eq!(after.warnings().len(), 1);
        assert!(after.warnings()[0].contains("sidebar:toggle"));
        assert!(after.warnings()[0].contains("view:split-v"));
    }

    #[test]
    fn a_value_with_an_argument_binds_the_command() {
        let mut registry = registry();
        registry.add(fixed("tab:select", &["1"])).unwrap();
        let text = "[tab]\n\"1\" = \"tab:select 1\"\n";
        let bindings = build(&keymap("/tmp/keymap.toml", text), &registry, "\\").unwrap();
        assert_eq!(
            bindings.lookup(Section::Tab, &sequence("1")),
            Some(CommandId("tab:select"))
        );
    }

    #[test]
    fn a_shortcut_uses_the_default_chord() {
        let bindings = build(&empty(), &registry(), "\\").unwrap();
        assert_eq!(
            bindings.shortcut_for(CommandId("sidebar:toggle")),
            Some("C-b".into())
        );
    }

    #[test]
    fn a_shortcut_follows_a_remapped_chord() {
        let text = "[mgr]\n\"C-b\" = \"view:split-v\"\n\"C-w v\" = \"sidebar:toggle\"\n";
        let bindings = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap();
        assert_eq!(
            bindings.shortcut_for(CommandId("sidebar:toggle")),
            Some("C-w v".into())
        );
        assert_eq!(
            bindings.shortcut_for(CommandId("view:split-v")),
            Some("C-b".into())
        );
    }

    #[test]
    fn a_shortcut_uses_the_first_of_several_chords() {
        let mut registry = registry();
        registry
            .add(fixed("file:trash", &["Ctrl+m", "Ctrl+k"]))
            .unwrap();
        let bindings = build(&empty(), &registry, "\\").unwrap();
        assert_eq!(
            bindings.shortcut_for(CommandId("file:trash")),
            Some("C-k".into())
        );
    }

    #[test]
    fn a_shortcut_prefers_the_mgr_section() {
        let text = "[sidebar]\n\"C-s\" = \"sidebar:toggle\"\n";
        let bindings = build(&keymap("/tmp/keymap.toml", text), &registry(), "\\").unwrap();
        assert_eq!(
            bindings.shortcut_for(CommandId("sidebar:toggle")),
            Some("C-b".into())
        );
    }

    #[test]
    fn a_missing_command_has_no_shortcut() {
        let bindings = build(&empty(), &registry(), "\\").unwrap();
        assert_eq!(bindings.shortcut_for(CommandId("no:such")), None);
    }

    #[test]
    fn a_second_mgr_table_names_its_line() {
        let text = "[mgr]\n\"j\" = \"cursor:down\"\n\n[mgr]\n\"k\" = \"cursor:up\"\n";
        let error = Keymap::from_text(Path::new("/tmp/keymap.toml"), text).unwrap_err();
        assert!(error.line.is_some());
        assert!(error.to_string().contains("line"));
    }
}
