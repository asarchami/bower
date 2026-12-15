use std::collections::HashMap;

use bower_shared::{BowerError, ErrorKind};

use crate::{Command, CommandId, Group};

#[derive(Default)]
/// Every command of the app, by id (design section 9, D-29).
pub struct Registry {
    commands: Vec<Box<dyn Command>>,
    index: HashMap<&'static str, usize>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one command. A second command with the same id fails (R-47).
    pub fn add(&mut self, command: Box<dyn Command>) -> Result<(), BowerError> {
        let id = command.id().as_str();
        if self.index.contains_key(id) {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                format!("the command {id} is already in the registry"),
            ));
        }
        self.index.insert(id, self.commands.len());
        self.commands.push(command);
        Ok(())
    }

    /// The command with the id `id`, if the registry holds it.
    pub fn get(&self, id: CommandId) -> Option<&dyn Command> {
        self.index
            .get(id.as_str())
            .map(|index| self.commands[*index].as_ref())
    }

    /// Every command, in add order.
    pub fn iter(&self) -> impl Iterator<Item = &dyn Command> {
        self.commands.iter().map(|command| command.as_ref())
    }

    /// The commands of one group, in add order.
    pub fn group(&self, group: Group) -> Vec<&dyn Command> {
        self.iter()
            .filter(|command| command.group() == group)
            .collect()
    }

    /// The number of commands.
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// True when the registry holds no command.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Every id, sorted, for the registry test (W6-T6).
    pub fn ids(&self) -> Vec<&'static str> {
        let mut ids: Vec<&'static str> = self.index.keys().copied().collect();
        ids.sort_unstable();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CmdCtx, InputSpec, Outcome};

    struct Fake {
        id: CommandId,
        group: Group,
    }

    impl Command for Fake {
        fn id(&self) -> CommandId {
            self.id
        }

        fn title(&self) -> &'static str {
            "Fake"
        }

        fn group(&self) -> Group {
            self.group
        }

        fn default_keys(&self) -> &'static [&'static str] {
            &[]
        }

        fn run(&self, _cx: &mut CmdCtx) -> Outcome {
            Outcome::NeedsInput(InputSpec::new("name"))
        }
    }

    fn fake(id: &'static str, group: Group) -> Box<dyn Command> {
        Box::new(Fake {
            id: CommandId(id),
            group,
        })
    }

    #[test]
    fn a_command_is_found_by_its_id() {
        let mut registry = Registry::new();
        registry.add(fake("file:trash", Group::File)).unwrap();
        registry.add(fake("tab:new", Group::Tab)).unwrap();
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.get(CommandId("tab:new")).unwrap().title(), "Fake");
        assert!(registry.get(CommandId("app:quit")).is_none());
        assert_eq!(registry.group(Group::File).len(), 1);
        assert_eq!(registry.ids(), vec!["file:trash", "tab:new"]);
    }

    #[test]
    fn a_second_command_with_one_id_fails() {
        let mut registry = Registry::new();
        registry.add(fake("cursor:down", Group::Navigate)).unwrap();
        let error = registry
            .add(fake("cursor:down", Group::Navigate))
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert!(error.message.contains("cursor:down"));
    }
}
