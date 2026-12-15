//! The key hint panel (R-67, R-68, DR-10, design section 18).
//!
//! The chord trie holds the pending sequence. A node with two or more children
//! starts the `hint_delay` timer. The panel then lists each child: the chord,
//! the section, and the title of the command. The module holds plain data and
//! pure functions, so a test reads it with no window.

use bower_core::{Bindings, Chord, CommandId, Registry, Section};

/// The most rows that the panel lists (R-67).
///
/// A prefix with more children keeps the first ten rows in chord order. The
/// window scrolls the list (design section 18). This data layer stops at the
/// same ten rows.
pub const MAX_ROWS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the hint panel.
pub struct HintRow {
    /// The chord text of the child, for example `g` or `C-w`.
    pub key: String,
    /// The name of the keymap section that holds the chord.
    pub section: String,
    /// The title of the command. A child without a command holds no text.
    pub title: String,
    /// True when the command cannot run now, so the row draws dim (R-95).
    pub disabled: bool,
}

/// The title of a prefix child that holds no command (R-92).
///
/// A which-key menu names its group, so the pane layer reads `Pane`. A prefix
/// with no row here draws no title.
const GROUP_TITLES: &[(&str, &str)] = &[("p", "Pane"), ("t", "Tabs")];

/// The title of one child: its command, or the name of its group.
fn title_of(key: &str, id: Option<CommandId>, registry: &Registry) -> String {
    if let Some(command) = id.and_then(|id| registry.get(id)) {
        return command.title().to_string();
    }
    GROUP_TITLES
        .iter()
        .find(|(chord, _)| *chord == key)
        .map(|(_, name)| (*name).to_string())
        .unwrap_or_default()
}

/// The inputs of one rows call (R-148).
pub struct RowsInput<'a> {
    /// The current key bindings.
    pub bindings: &'a Bindings,
    /// The command registry.
    pub registry: &'a Registry,
    /// The focus section of the pending prefix.
    pub section: Section,
    /// The chords of the pending prefix.
    pub pending: &'a [Chord],
    /// The count of open tabs.
    pub tabs: usize,
}

/// The rows below one pending prefix, capped at `MAX_ROWS` (R-67, R-68).
///
/// The function reads the current bindings. A caller shows a new chord after a
/// hot reload with no restart (R-68, R-49).
pub fn rows(input: RowsInput<'_>) -> Vec<HintRow> {
    rows_from(input)
}

/// The rows below one pending prefix from one context (R-67, R-68).
fn rows_from(context: RowsInput<'_>) -> Vec<HintRow> {
    context
        .bindings
        .children(context.section, context.pending)
        .into_iter()
        .take(MAX_ROWS)
        .map(|(chord, id)| {
            let key = chord.to_string();
            HintRow {
                section: context.section.name().to_string(),
                title: title_of(&key, id, context.registry),
                disabled: id.is_some_and(|id| !crate::menu::tab_ready(id.as_str(), context.tabs)),
                key,
            }
        })
        .collect()
}

#[derive(Debug)]
/// The state of the hint panel (design section 18).
pub struct HintPanel {
    /// The focus section of the pending prefix.
    pub section: Section,
    /// The chords of the pending prefix.
    pub pending: Vec<Chord>,
    /// The delay before the panel opens, in milliseconds.
    pub delay_ms: u64,
    /// The elapsed time of the pending prefix, in milliseconds.
    pub elapsed_ms: u64,
    /// The drawn rows below the pending prefix.
    pub rows: Vec<HintRow>,
}

impl HintPanel {
    /// A panel with no rows. The timer starts at zero.
    pub fn new(section: Section, pending: Vec<Chord>, delay_ms: u64) -> Self {
        Self {
            section,
            pending,
            delay_ms,
            elapsed_ms: 0,
            rows: Vec::new(),
        }
    }

    /// Read the keymap again, so a hot reload shows a new chord at once (R-68).
    pub fn refresh(&mut self, bindings: &Bindings, registry: &Registry, tabs: usize) {
        self.rows = rows_from(RowsInput {
            bindings,
            registry,
            section: self.section,
            pending: &self.pending,
            tabs,
        });
    }

    /// Add one timer step.
    pub fn tick(&mut self, delta_ms: u64) {
        self.elapsed_ms = self.elapsed_ms.saturating_add(delta_ms);
    }

    /// True when the delay elapses and the prefix holds two or more children
    /// (design section 18).
    pub fn is_open(&self) -> bool {
        self.elapsed_ms >= self.delay_ms && self.rows.len() >= 2
    }

    /// Clear the sequence and the rows (R-69).
    pub fn close(&mut self) {
        self.pending.clear();
        self.rows.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::Keymap;
    use bower_core::{build_keymap, full_registry, parse_sequence};

    use super::*;

    /// The leader of `keymap.toml` (design section 3.6).
    const LEADER: &str = "\\";

    /// `g` calls Top, and `gg` calls Bottom.
    const TWO_BINDINGS: &str = r#"
[mgr]
g = "cursor:top"
gg = "cursor:bottom"
"#;

    /// `g` calls Top, and `gt` calls Bottom.
    const REMAP: &str = r#"
[mgr]
g = "cursor:top"
gt = "cursor:bottom"
"#;

    /// Twelve chords below the prefix `z` in the sidebar section.
    const TWELVE_CHORDS: &str = r#"
[sidebar]
za = "cursor:down"
zb = "cursor:down"
zc = "cursor:down"
zd = "cursor:down"
ze = "cursor:down"
zf = "cursor:down"
zg = "cursor:down"
zh = "cursor:down"
zi = "cursor:down"
zj = "cursor:down"
zk = "cursor:down"
zl = "cursor:down"
"#;

    fn bindings_of(text: &str) -> Bindings {
        let keymap = Keymap::from_text(Path::new("keymap.toml"), text).unwrap();
        build_keymap(&keymap, &full_registry(), LEADER).unwrap()
    }

    fn prefix(text: &str) -> Vec<Chord> {
        parse_sequence(text).unwrap().chords().to_vec()
    }

    #[test]
    fn a_prefix_row_names_the_child_chord_and_the_command_title() {
        let bindings = bindings_of(TWO_BINDINGS);
        let list = rows(RowsInput {
            bindings: &bindings,
            registry: &full_registry(),
            section: Section::Mgr,
            pending: &prefix("g"),
            tabs: 3,
        });
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "g");
        assert_eq!(list[0].section, "mgr");
        assert_eq!(list[0].title, "Bottom");
    }

    #[test]
    fn a_prefix_child_names_its_group() {
        // The full catalog holds twelve children below Ctrl+w, so the first
        // ten keep the pane group and drop the tab group. A smaller registry
        // keeps both group rows in the ten-row window.
        let mut registry = bower_core::Registry::new();
        for command in bower_core::tab_commands()
            .into_iter()
            .chain(bower_core::nav_commands())
        {
            registry.add(command).unwrap();
        }
        let keymap = Keymap::from_text(Path::new("keymap.toml"), TWO_BINDINGS).unwrap();
        let bindings = build_keymap(&keymap, &registry, LEADER).unwrap();
        let list = rows(RowsInput {
            bindings: &bindings,
            registry: &registry,
            section: Section::Mgr,
            pending: &prefix("Ctrl+w"),
            tabs: 3,
        });
        let pane = list
            .iter()
            .find(|row| row.key == "p")
            .expect("the pane group holds a row");
        assert_eq!(pane.title, "Pane");
        let tabs = list
            .iter()
            .find(|row| row.key == "t")
            .expect("the tab group holds a row");
        assert_eq!(tabs.title, "Tabs");
        assert!(list.iter().all(|row| row.title != "+"));
        let full = rows(RowsInput {
            bindings: &bindings_of(TWO_BINDINGS),
            registry: &full_registry(),
            section: Section::Mgr,
            pending: &prefix("Ctrl+w"),
            tabs: 3,
        });
        assert_eq!(full.len(), MAX_ROWS);
        assert!(
            full.iter()
                .any(|row| row.key == "A" && row.title == "Add file favorite")
        );
    }

    #[test]
    fn a_tab_row_reads_disabled_with_one_tab() {
        let bindings = bindings_of(TWO_BINDINGS);
        let list = rows(RowsInput {
            bindings: &bindings,
            registry: &full_registry(),
            section: Section::Mgr,
            pending: &prefix("Ctrl+w t"),
            tabs: 1,
        });
        let close = list
            .iter()
            .find(|row| row.key == "q")
            .expect("the close row is there");
        assert!(close.disabled);
        let others = list
            .iter()
            .find(|row| row.key == "Q")
            .expect("the close-others row is there");
        assert!(others.disabled);
        let new = list
            .iter()
            .find(|row| row.key == "n")
            .expect("the new-tab row is there");
        assert!(!new.disabled);
    }

    #[test]
    fn the_panel_opens_only_after_the_delay() {
        let bindings = bindings_of(TWO_BINDINGS);
        let registry = full_registry();
        let mut panel = HintPanel::new(Section::Mgr, prefix("Ctrl+w"), 300);
        panel.refresh(&bindings, &registry, 3);
        assert!(panel.rows.len() >= 2);
        assert!(!panel.is_open());
        panel.tick(299);
        assert!(!panel.is_open());
        panel.tick(1);
        assert!(panel.is_open());
    }

    #[test]
    fn a_refresh_reads_a_new_chord_with_no_restart() {
        let registry = full_registry();
        let mut panel = HintPanel::new(Section::Mgr, prefix("g"), 0);
        panel.refresh(&bindings_of(TWO_BINDINGS), &registry, 3);
        assert_eq!(panel.rows.len(), 1);
        assert_eq!(panel.rows[0].key, "g");
        assert_eq!(panel.rows[0].title, "Bottom");

        panel.refresh(&bindings_of(REMAP), &registry, 3);
        assert!(panel.is_open());
        assert_eq!(panel.rows.len(), 2);
        assert_eq!(panel.rows[0].key, "g");
        assert_eq!(panel.rows[0].title, "Top");
        assert_eq!(panel.rows[1].key, "t");
        assert_eq!(panel.rows[1].title, "Bottom");
    }

    #[test]
    fn the_rows_stop_at_the_maximum() {
        let bindings = bindings_of(TWELVE_CHORDS);
        let pending = prefix("z");
        assert_eq!(bindings.children(Section::Sidebar, &pending).len(), 12);
        let list = rows(RowsInput {
            bindings: &bindings,
            registry: &full_registry(),
            section: Section::Sidebar,
            pending: &pending,
            tabs: 3,
        });
        assert_eq!(list.len(), MAX_ROWS);
        assert_eq!(list[0].key, "a");
        assert_eq!(list[MAX_ROWS - 1].key, "j");
        assert!(list.iter().all(|row| row.title == "Down"));
    }

    #[test]
    fn close_drops_the_rows() {
        let registry = full_registry();
        let mut panel = HintPanel::new(Section::Mgr, prefix("g"), 0);
        panel.refresh(&bindings_of(REMAP), &registry, 3);
        assert!(panel.is_open());
        panel.close();
        assert!(panel.pending.is_empty());
        assert!(panel.rows.is_empty());
        assert!(!panel.is_open());
    }
}
