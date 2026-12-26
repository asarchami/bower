//! The key dispatch: the trie walk and the command run (design sections 3.3,
//! 9, and 18).
//!
//! The module holds plain data and pure functions, so a test walks the keymap
//! with no window.

use std::collections::BTreeSet;

use bower_core::{Bindings, Chord, CmdCtx, CommandId, Outcome, Registry, Section, Sequence};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The answer of one chord press (design section 9).
pub enum Step {
    /// The pending chords are a prefix. The keymap waits for more keys.
    Prefix,
    /// The pending chords call a command.
    Run(CommandId),
    /// The pending chords call no command and lead to no longer binding.
    Miss,
}

/// The state of the key walk (design sections 9 and 18).
pub struct Dispatcher {
    /// The key bindings of the current keymap.
    pub bindings: Bindings,
    /// The command registry that the bindings name.
    pub registry: Registry,
    /// The chords that the trie holds at this moment.
    pub pending: Vec<Chord>,
    /// The focus section that the key walk reads first.
    pub section: Section,
}

impl Dispatcher {
    /// Build a dispatcher for the manager section. `mgr` holds the pane keys.
    pub fn new(bindings: Bindings, registry: Registry) -> Self {
        Self {
            bindings,
            registry,
            pending: Vec::new(),
            section: Section::Mgr,
        }
    }

    /// Walk one chord into the trie and answer the step (design section 9).
    ///
    /// An exact command runs even when the node holds children, so `g` and
    /// `gg` live together. A complete chord clears the pending list. A
    /// sequence with no command and no child clears it too (design section 18).
    pub fn press(&mut self, chord: Chord) -> Step {
        self.pending.push(chord);
        let sequence = Sequence(self.pending.clone().into_boxed_slice());
        // The region section wins, and `mgr` answers a key that the region
        // does not bind, so `Ctrl+h` still leaves the sidebar (D-32, D-46).
        let sections = if self.section == Section::Mgr {
            vec![Section::Mgr]
        } else {
            vec![self.section, Section::Mgr]
        };
        for section in &sections {
            if let Some(id) = self.bindings.lookup(*section, &sequence) {
                self.pending.clear();
                return Step::Run(id);
            }
        }
        if sections
            .iter()
            .any(|section| self.bindings.is_prefix(*section, &sequence))
        {
            return Step::Prefix;
        }
        self.pending.clear();
        Step::Miss
    }

    /// Replace the key bindings and drop any pending key sequence.
    pub fn set_bindings(&mut self, bindings: Bindings) {
        self.bindings = bindings;
        self.pending.clear();
    }

    /// Clear the pending list, for example on `Esc` (R-69).
    pub fn reset(&mut self) {
        self.pending.clear();
    }

    /// The children of the pending prefix, for the hint panel (R-67).
    ///
    /// The list is empty while no chord waits, because the panel draws no row
    /// before the first chord of a sequence. A focus section other than `mgr`
    /// appends the `mgr` children that its own children do not shadow (D-5).
    pub fn hints(&self) -> Vec<(String, Option<CommandId>)> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        let mut children = self.bindings.children(self.section, &self.pending);
        if self.section != Section::Mgr {
            let held: BTreeSet<Chord> = children.iter().map(|(chord, _)| chord.clone()).collect();
            children.extend(
                self.bindings
                    .children(Section::Mgr, &self.pending)
                    .into_iter()
                    .filter(|(chord, _)| !held.contains(chord)),
            );
        }
        children
            .into_iter()
            .map(|(chord, id)| (chord.to_string(), id))
            .collect()
    }
}

/// Run one command through the registry and answer its outcome.
///
/// A missing id answers a rejected outcome, so the view shows a notice and the
/// app keeps running.
pub fn run(registry: &Registry, id: CommandId, cx: &mut CmdCtx) -> Outcome {
    match registry.get(id) {
        Some(command) => command.run(cx),
        None => Outcome::rejected("the command is missing"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use bower_config::{Keymap, defaults};
    use bower_core::{AppState, FocusId, Notifier, TaskEngine, build_keymap};
    use bower_fs::{Local, Storage};

    use super::*;

    /// The leader of `keymap.toml` (design section 3.6).
    const LEADER: &str = "\\";

    /// The bindings of the shipped keymap over the full registry.
    fn bindings() -> Bindings {
        let keymap = Keymap::from_text(Path::new("keymap.toml"), defaults::KEYMAP_TEXT).unwrap();
        build_keymap(&keymap, &bower_core::full_registry(), LEADER).unwrap()
    }

    fn dispatcher() -> Dispatcher {
        Dispatcher::new(bindings(), bower_core::full_registry())
    }

    fn chord(text: &str) -> Chord {
        bower_core::parse_sequence(text).unwrap().chords()[0].clone()
    }

    #[test]
    fn one_key_runs_one_command() {
        let mut dispatcher = dispatcher();
        assert_eq!(
            dispatcher.press(chord("j")),
            Step::Run(CommandId("cursor:down"))
        );
        assert!(dispatcher.pending.is_empty());
    }

    #[test]
    fn a_prefix_waits_and_the_second_key_runs_the_command() {
        let mut dispatcher = dispatcher();
        assert_eq!(dispatcher.press(chord("g")), Step::Prefix);
        assert_eq!(dispatcher.pending.len(), 1);
        assert_eq!(
            dispatcher.press(chord("g")),
            Step::Run(CommandId("cursor:top"))
        );
        assert!(dispatcher.pending.is_empty());
    }

    #[test]
    fn an_unbound_key_answers_miss_and_clears_the_pending_list() {
        let mut dispatcher = dispatcher();
        assert_eq!(dispatcher.press(chord("g")), Step::Prefix);
        assert_eq!(dispatcher.press(chord("z")), Step::Miss);
        assert!(dispatcher.pending.is_empty());
        assert_eq!(dispatcher.press(chord("z")), Step::Miss);
    }

    #[test]
    fn the_dot_key_runs_the_hidden_toggle() {
        let mut dispatcher = dispatcher();
        assert_eq!(
            dispatcher.press(chord(".")),
            Step::Run(CommandId("view:toggle-hidden"))
        );
    }

    #[test]
    fn the_sidebar_section_answers_l_and_enter() {
        let mut dispatcher = dispatcher();
        dispatcher.section = Section::Sidebar;
        assert_eq!(
            dispatcher.press(chord("l")),
            Step::Run(CommandId("sidebar:goto"))
        );
        assert_eq!(
            dispatcher.press(chord("Enter")),
            Step::Run(CommandId("sidebar:goto"))
        );
    }

    #[test]
    fn the_sidebar_section_moves_its_own_cursor() {
        let mut dispatcher = dispatcher();
        dispatcher.section = Section::Sidebar;
        assert_eq!(
            dispatcher.press(chord("j")),
            Step::Run(CommandId("sidebar:cursor-down"))
        );
    }

    #[test]
    fn set_bindings_swaps_the_bindings_and_clears_the_pending_sequence() {
        let mut dispatcher = dispatcher();
        assert_eq!(dispatcher.press(chord("g")), Step::Prefix);
        assert_eq!(dispatcher.pending.len(), 1);
        let text = defaults::KEYMAP_TEXT.replacen(
            "\"j\"        = \"cursor:down\"",
            "\"j\"        = \"cursor:up\"",
            1,
        );
        let keymap = Keymap::from_text(Path::new("keymap.toml"), &text).unwrap();
        let updated = build_keymap(&keymap, &bower_core::full_registry(), LEADER).unwrap();
        dispatcher.set_bindings(updated);
        assert!(dispatcher.pending.is_empty());
        assert!(dispatcher.hints().is_empty());
        assert_eq!(
            dispatcher.press(chord("j")),
            Step::Run(CommandId("cursor:up"))
        );
    }

    #[test]
    fn the_hints_of_a_prefix_name_the_children() {
        let mut dispatcher = dispatcher();
        dispatcher.press(chord("g"));
        assert_eq!(
            dispatcher.hints(),
            vec![("g".to_string(), Some(CommandId("cursor:top")))]
        );
        dispatcher.reset();
        assert!(dispatcher.hints().is_empty());
    }

    #[test]
    fn the_sidebar_section_shows_the_shared_context_menu_hint() {
        let mut dispatcher = dispatcher();
        dispatcher.section = Section::Sidebar;
        assert_eq!(dispatcher.press(chord(",")), Step::Prefix);
        assert!(
            dispatcher
                .hints()
                .contains(&(",".to_string(), Some(CommandId("input:context-menu"))))
        );
        assert_eq!(
            dispatcher.press(chord(",")),
            Step::Run(CommandId("input:context-menu"))
        );
        assert!(dispatcher.pending.is_empty());
    }

    #[test]
    fn the_sidebar_section_keeps_the_mgr_comma_chords() {
        for (key, id) in [
            ("M", "device:mount"),
            ("U", "device:unmount"),
            ("X", "device:eject"),
        ] {
            let mut dispatcher = dispatcher();
            dispatcher.section = Section::Sidebar;
            assert_eq!(dispatcher.press(chord(",")), Step::Prefix);
            assert_eq!(dispatcher.press(chord(key)), Step::Run(CommandId(id)));
        }
    }

    #[test]
    fn the_sidebar_section_shadows_the_mgr_children_with_its_own() {
        let text = r#"
[mgr]
",," = "input:context-menu"
",M" = "device:mount"
[sidebar]
",M" = "sidebar:goto"
"#;
        let keymap = Keymap::from_text(Path::new("keymap.toml"), text).unwrap();
        let bindings = build_keymap(&keymap, &bower_core::full_registry(), LEADER).unwrap();
        let mut dispatcher = Dispatcher::new(bindings, bower_core::full_registry());
        dispatcher.section = Section::Sidebar;
        assert_eq!(dispatcher.press(chord(",")), Step::Prefix);
        let hints = dispatcher.hints();
        assert!(hints.contains(&(",".to_string(), Some(CommandId("input:context-menu")))));
        assert!(hints.contains(&("M".to_string(), Some(CommandId("sidebar:goto")))));
        assert_eq!(hints.iter().filter(|(key, _)| key == "M").count(), 1);
    }

    /// One test state with its storage, task engine, notifier, and rules.
    struct CtxFixture {
        state: AppState,
        storage: Arc<dyn Storage>,
        tasks: TaskEngine,
        notify: Notifier,
        preview: bower_core::PreviewRules,
        io: bower_core::InlineSubmit,
    }

    impl CtxFixture {
        fn new() -> Self {
            let storage: Arc<dyn Storage> = Arc::new(Local::new());
            let tasks = TaskEngine::new(1, Arc::clone(&storage));
            Self {
                state: AppState::default(),
                storage,
                tasks,
                notify: Notifier::new(),
                preview: bower_core::PreviewRules::default(),
                io: bower_core::InlineSubmit::new(),
            }
        }

        fn ctx(&mut self) -> CmdCtx<'_> {
            CmdCtx {
                state: &mut self.state,
                storage: &self.storage,
                tasks: &self.tasks,
                notify: &self.notify,
                target: FocusId::Sidebar,
                shell_template: "",
                terminal_template: "",
                opener_rules: &[],
                preview: &self.preview,
                favorite_prompt_dir: false,
                favorite_prompt_file: false,
                answer: None,
                io: &self.io,
            }
        }
    }

    #[test]
    fn a_missing_command_answers_a_rejected_outcome() {
        let registry = bower_core::full_registry();
        let mut fixture = CtxFixture::new();
        let mut cx = fixture.ctx();
        assert_eq!(
            run(&registry, CommandId("no:such"), &mut cx),
            Outcome::rejected("the command is missing")
        );
    }
}
