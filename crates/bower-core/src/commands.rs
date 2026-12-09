//! The first commands of the registry (design section 9.1, D-29).
//!
//! A command holds no state. It changes the app state through `CmdCtx`.

use crate::{CmdCtx, Command, CommandId, Group, Outcome, Sequence};

/// Collapse or restore the preview panel (R-9).
///
/// The default chord `Ctrl+p` lives in `keymap.toml` and in design section
/// 9.1. `default_keys` is empty until the keymap loader reads the table in W6.
#[derive(Clone, Copy, Debug, Default)]
pub struct TogglePreview;

impl Command for TogglePreview {
    fn id(&self) -> CommandId {
        CommandId("preview:toggle")
    }

    fn title(&self) -> &'static str {
        "Toggle preview"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [Sequence] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.preview.toggle();
        Outcome::Handled
    }
}

/// The commands that wave 3 ships.
///
/// The full registry table of design section 9.1 joins here in W6.
pub fn preview_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(TogglePreview)]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_fs::{Local, Storage};
    use bower_shared::{Listing, Location, PaneId, TabId};

    use super::*;
    use crate::layout::{Pane, Tab};
    use crate::state::AppState;

    fn state() -> AppState {
        let at = Location::new_local("/tmp");
        let pane = Pane::new(PaneId(1), Listing::empty(at, 0));
        AppState::new(Tab::new(TabId(1), pane))
    }

    #[test]
    fn the_command_holds_its_id_and_group() {
        let command = TogglePreview;
        assert_eq!(command.id().as_str(), "preview:toggle");
        assert_eq!(command.id().area(), "preview");
        assert_eq!(command.title(), "Toggle preview");
        assert_eq!(command.group(), Group::View);
        assert!(command.default_keys().is_empty());
    }

    #[test]
    fn the_command_flips_the_panel_and_keeps_the_width() {
        let storage: Arc<dyn Storage> = Arc::new(Local);
        let mut state = state();
        state.preview.width = 0.24;
        {
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                target: crate::FocusId::Preview,
            };
            assert_eq!(TogglePreview.run(&mut cx), Outcome::Handled);
        }
        assert!(state.preview.collapsed);
        assert_eq!(state.preview.width, 0.24);
        {
            let mut cx = CmdCtx {
                state: &mut state,
                storage: &storage,
                target: crate::FocusId::Preview,
            };
            assert_eq!(TogglePreview.run(&mut cx), Outcome::Handled);
        }
        assert!(!state.preview.collapsed);
        assert_eq!(state.preview.width, 0.24);
    }

    #[test]
    fn the_list_holds_one_command() {
        let commands = preview_commands();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].id().as_str(), "preview:toggle");
    }
}
